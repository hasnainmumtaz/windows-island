//! All WinRT work stays on a background MTA. Painting only reads an Arc snapshot.

use std::{
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::{
    core::Result,
    Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat,
        BitmapTransform, ColorManagementMode, ExifOrientationMode,
    },
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

#[derive(Clone, Copy, Debug)]
pub enum Command {
    Previous,
    Toggle,
    Next,
}

pub struct Cover {
    pub width: u32,
    pub height: u32,
    /// Straight-alpha sRGB, in RGBA order.
    pub rgba: Vec<u8>,
}

pub struct Track {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub cover: Option<Arc<Cover>>,
    /// Elapsed and total time in seconds. Zero duration denotes a live or unknown timeline.
    pub position: f64,
    pub duration: f64,
    sampled: Instant,
    rate: f64,
}

impl Track {
    #[cfg(test)]
    pub fn sample() -> Self {
        Self {
            title: "Morning playlist".into(),
            artist: "Sample".into(),
            playing: true,
            cover: None,
            position: 20.,
            duration: 120.,
            sampled: Instant::now(),
            rate: 0.,
        }
    }

    pub fn position_now(&self) -> f64 {
        (self.position + self.sampled.elapsed().as_secs_f64() * self.rate).clamp(0.0, self.duration)
    }
}

type Snapshot = Arc<Mutex<Option<Arc<Track>>>>;

pub struct Media {
    track: Snapshot,
    tx: mpsc::SyncSender<Command>,
}

impl Media {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::sync_channel(8);
        let track = Snapshot::default();
        let shared = track.clone();
        let _ = thread::Builder::new()
            .name("now-playing".into())
            .spawn(move || {
                // SAFETY: This is a fresh worker thread. Drop every WinRT object before
                // balancing its successful initialization on the same thread.
                if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok() {
                    poll(shared, rx);
                    unsafe { RoUninitialize() };
                }
            });
        Self { track, tx }
    }

    pub fn current(&self) -> Option<Arc<Track>> {
        self.track.lock().ok()?.clone()
    }

    pub fn send(&self, cmd: Command) {
        let _ = self.tx.try_send(cmd);
    }
}

fn poll(shared: Snapshot, rx: mpsc::Receiver<Command>) {
    let mut manager = None;
    let mut art = ArtCache::default();
    loop {
        if manager.is_none() {
            manager = Manager::RequestAsync().and_then(|op| op.get()).ok();
        }
        let session = manager.as_ref().and_then(|m| m.GetCurrentSession().ok());
        let track = session
            .as_ref()
            .and_then(|s| read_track(s, &mut art).ok().flatten());
        if let Ok(mut lock) = shared.lock() {
            *lock = track.map(Arc::new);
        }
        let wait = if manager.is_none() {
            15_000
        } else if session.is_none() {
            1_200
        } else {
            650
        };
        match rx.recv_timeout(Duration::from_millis(wait)) {
            Ok(cmd) => {
                // Target the session that supplied the displayed track. Never send
                // global media keys to an unrelated app if this session disappears.
                if let Some(s) = &session {
                    let _ = control(s, cmd);
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

fn control(session: &Session, cmd: Command) -> Result<bool> {
    match cmd {
        Command::Previous => session.TrySkipPreviousAsync()?.get(),
        Command::Next => session.TrySkipNextAsync()?.get(),
        Command::Toggle => {
            let info = session.GetPlaybackInfo()?;
            if info.Controls()?.IsPlayPauseToggleEnabled()? {
                session.TryTogglePlayPauseAsync()?.get()
            } else if info.PlaybackStatus()? == Status::Playing {
                session.TryPauseAsync()?.get()
            } else {
                session.TryPlayAsync()?.get()
            }
        }
    }
}

fn read_track(session: &Session, art: &mut ArtCache) -> Result<Option<Track>> {
    let info = session.GetPlaybackInfo()?;
    let status = info.PlaybackStatus()?;
    if status == Status::Closed {
        return Ok(None);
    }
    let props = session.TryGetMediaPropertiesAsync()?.get()?;
    let title = props.Title()?.to_string_lossy();
    if title.trim().is_empty() {
        return Ok(None);
    }
    let mut artist = props.Artist().unwrap_or_default().to_string_lossy();
    if artist.trim().is_empty() {
        artist = props.AlbumArtist().unwrap_or_default().to_string_lossy();
    }
    let playing = status == Status::Playing;
    let rate = if playing {
        info.PlaybackRate()
            .and_then(|r| r.Value())
            .ok()
            .filter(|r| r.is_finite() && *r > 0.0 && *r <= 16.0)
            .unwrap_or(1.0)
    } else {
        0.0
    };
    let key = (
        session
            .SourceAppUserModelId()
            .unwrap_or_default()
            .to_string_lossy(),
        title.clone(),
        artist.clone(),
        props.AlbumTitle().unwrap_or_default().to_string_lossy(),
    );
    if art.key != key
        || (art.cover.is_none() && art.retry.is_some_and(|time| Instant::now() >= time))
    {
        art.key = key;
        art.cover = decode_cover(&props).ok().flatten().map(Arc::new);
        // Some players publish text before artwork.
        art.retry = Some(Instant::now() + Duration::from_secs(12));
    }
    let (position, duration) = timeline(session, rate).unwrap_or_default();
    Ok(Some(Track {
        title,
        artist,
        playing,
        position,
        duration,
        cover: art.cover.clone(),
        sampled: Instant::now(),
        rate,
    }))
}

fn timeline(session: &Session, rate: f64) -> Result<(f64, f64)> {
    const TICKS: f64 = 10_000_000.0;
    let t = session.GetTimelineProperties()?;
    let start = t.StartTime()?.Duration;
    let duration = t.EndTime()?.Duration.saturating_sub(start) as f64 / TICKS;
    if duration <= 0.0 {
        return Ok((0.0, 0.0));
    }
    let position = t.Position()?.Duration.saturating_sub(start) as f64 / TICKS;
    // Position is a sample at LastUpdatedTime. Windows DateTime starts in 1601.
    let updated = t.LastUpdatedTime().map(|d| d.UniversalTime).unwrap_or(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    let age = now + 11_644_473_600.0 - updated as f64 / TICKS;
    let extra = if (0.0..=duration).contains(&age) {
        age * rate
    } else {
        0.0
    };
    Ok(((position + extra).clamp(0.0, duration), duration))
}

#[derive(Default)]
struct ArtCache {
    key: (String, String, String, String),
    cover: Option<Arc<Cover>>,
    retry: Option<Instant>,
}

fn decode_cover(props: &Properties) -> Result<Option<Cover>> {
    let stream = props.Thumbnail()?.OpenReadAsync()?.get()?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?.get()?;
    let (w, h) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
    if w == 0 || h == 0 || w.max(h) > 16_384 || w * h > 48_000_000 {
        return Ok(None);
    }
    let scale = |v: u32| (v * 192 / w.max(h).max(192)).max(1);
    let (width, height) = (scale(w), scale(h));
    let transform = BitmapTransform::new()?;
    transform.SetScaledWidth(width)?;
    transform.SetScaledHeight(height)?;
    transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    let pixels = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Rgba8,
            BitmapAlphaMode::Straight,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::ColorManageToSRgb,
        )?
        .get()?
        .DetachPixelData()?;
    if pixels.len() != (width * height * 4) as usize {
        return Ok(None);
    }
    Ok(Some(Cover {
        width,
        height,
        rgba: pixels.to_vec(),
    }))
}
