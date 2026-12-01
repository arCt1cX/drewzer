//! Media keys and the Windows media overlay (System Media Transport Controls).
//! Uses a `MediaPlayer` only as a host for SMTC (its own playback is disabled),
//! so the controls work even when the window is closed (tray mode).

#[derive(Clone, Copy, Debug)]
pub enum Button {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
}

pub struct Media {
    #[cfg(windows)]
    _player: windows::Media::Playback::MediaPlayer,
    #[cfg(windows)]
    smtc: windows::Media::SystemMediaTransportControls,
}

impl Media {
    pub fn new(on_button: impl Fn(Button) + Send + Sync + 'static) -> Option<Self> {
        #[cfg(windows)]
        {
            use windows::Foundation::TypedEventHandler;
            use windows::Media::Playback::MediaPlayer;
            use windows::Media::{SystemMediaTransportControls, SystemMediaTransportControlsButton as B, SystemMediaTransportControlsButtonPressedEventArgs};
            let player = MediaPlayer::new().ok()?;
            let _ = player.CommandManager().and_then(|c| c.SetIsEnabled(false));
            let smtc = player.SystemMediaTransportControls().ok()?;
            let _ = smtc.SetIsEnabled(true);
            let _ = smtc.SetIsPlayEnabled(true);
            let _ = smtc.SetIsPauseEnabled(true);
            let _ = smtc.SetIsNextEnabled(true);
            let _ = smtc.SetIsPreviousEnabled(true);
            let _ = smtc.SetIsStopEnabled(true);
            let handler = TypedEventHandler::<SystemMediaTransportControls, SystemMediaTransportControlsButtonPressedEventArgs>::new(
                move |_, args| {
                    if let Ok(a) = args.ok() {
                        let b = match a.Button()? {
                            B::Play => Some(Button::Play),
                            B::Pause => Some(Button::Pause),
                            B::Next => Some(Button::Next),
                            B::Previous => Some(Button::Previous),
                            B::Stop => Some(Button::Stop),
                            _ => None,
                        };
                        if let Some(b) = b {
                            on_button(b);
                        }
                    }
                    Ok(())
                },
            );
            smtc.ButtonPressed(&handler).ok()?;
            return Some(Self { _player: player, smtc });
        }
        #[allow(unreachable_code)]
        None
    }

    /// Updates the overlay: title, artist, album, cover (http URL).
    pub fn set_track(&self, title: &str, artist: &str, album: &str, cover_url: &str) {
        #[cfg(windows)]
        {
            use windows::Foundation::Uri;
            use windows::Media::MediaPlaybackType;
            use windows::Storage::Streams::RandomAccessStreamReference;
            use windows::core::HSTRING;
            let Ok(du) = self.smtc.DisplayUpdater() else { return };
            let _ = du.SetType(MediaPlaybackType::Music);
            if let Ok(mp) = du.MusicProperties() {
                let _ = mp.SetTitle(&HSTRING::from(title));
                let _ = mp.SetArtist(&HSTRING::from(artist));
                let _ = mp.SetAlbumTitle(&HSTRING::from(album));
            }
            if !cover_url.is_empty() {
                if let Ok(uri) = Uri::CreateUri(&HSTRING::from(cover_url)) {
                    if let Ok(r) = RandomAccessStreamReference::CreateFromUri(&uri) {
                        let _ = du.SetThumbnail(&r);
                    }
                }
            }
            let _ = du.Update();
        }
    }

    pub fn set_playing(&self, playing: bool) {
        #[cfg(windows)]
        {
            use windows::Media::MediaPlaybackStatus;
            let _ = self.smtc.SetPlaybackStatus(if playing { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused });
        }
    }

    /// Rilascia il MediaPlayer di sistema (da chiamare prima di uscire).
    pub fn close(&self) {
        #[cfg(windows)]
        {
            let _ = self.smtc.SetIsEnabled(false);
            let _ = self._player.Close();
        }
    }

    pub fn set_stopped(&self) {
        #[cfg(windows)]
        {
            use windows::Media::MediaPlaybackStatus;
            let _ = self.smtc.SetPlaybackStatus(MediaPlaybackStatus::Stopped);
        }
    }
}
