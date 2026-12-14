//! Thin wrapper over rodio: one output device, one player at a time.

use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player};
use std::path::Path;
use std::time::Duration;

pub struct Audio {
    sink: Option<MixerDeviceSink>,
    player: Option<Player>,
    pub volume: f32,
    pub eq: std::sync::Arc<crate::eq::EqShared>,
}

impl Audio {
    pub fn new(volume: f32) -> Self {
        Self { sink: None, player: None, volume, eq: crate::eq::EqShared::new() }
    }

    pub fn play_file(&mut self, path: &Path) -> Result<(), String> {
        // stop the old track first so its file handle is released
        self.stop();
        if self.sink.is_none() {
            let mut s = DeviceSinkBuilder::open_default_sink().map_err(|e| format!("audio device: {e}"))?;
            s.log_on_drop(false);
            self.sink = Some(s);
        }
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let dec = Decoder::try_from(file).map_err(|e| format!("can't decode: {e}"))?;
        let p = Player::connect_new(self.sink.as_ref().unwrap().mixer());
        p.set_volume(self.volume);
        p.append(crate::eq::EqSource::new(dec, self.eq.clone()));
        self.player = Some(p);
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Some(p) = self.player.take() {
            p.stop();
        }
    }

    pub fn has_track(&self) -> bool {
        self.player.is_some()
    }

    pub fn is_paused(&self) -> bool {
        self.player.as_ref().map(|p| p.is_paused()).unwrap_or(true)
    }

    pub fn set_paused(&self, paused: bool) {
        if let Some(p) = &self.player {
            if paused { p.pause() } else { p.play() }
        }
    }

    pub fn finished(&self) -> bool {
        self.player.as_ref().map(|p| p.empty()).unwrap_or(false)
    }

    pub fn pos(&self) -> f32 {
        self.player.as_ref().map(|p| p.get_pos().as_secs_f32()).unwrap_or(0.0)
    }

    pub fn seek(&self, secs: f32) {
        if let Some(p) = &self.player {
            let _ = p.try_seek(Duration::from_secs_f32(secs.max(0.0)));
        }
    }

    pub fn set_volume(&mut self, v: f32) {
        self.volume = v;
        if let Some(p) = &self.player {
            p.set_volume(v);
        }
    }
}
