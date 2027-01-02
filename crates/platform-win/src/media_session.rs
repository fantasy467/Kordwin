//! P3-F system media integration: SMTC / taskbar / tray / global hotkeys.
//!
//! The **logic layer** (state machine, hotkey mapping, tray menu actions) is
//! platform-neutral and unit-tested on Linux. The Windows side wraps the real
//! APIs (`SystemMediaTransportControls` WinRT interop) behind `#[cfg(windows)]`
//! and is verified by cross-compilation; runtime behaviour is a G2 check.

use serde::{Deserialize, Serialize};

/// Playback state mirrored into SMTC / the taskbar button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaybackStatus {
    Stopped,
    Playing,
    Paused,
}

/// Snapshot pushed to SMTC and the tray tooltip.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaSessionSnapshot {
    pub title: String,
    pub artists: String,
    pub status: Option<PlaybackStatus>,
    pub position_secs: u64,
    pub duration_secs: Option<u64>,
}

/// Media session control surface. Implementations: Windows SMTC (G2 runtime
/// check) and the in-memory mirror below.
pub trait MediaSession: Send {
    fn update(&mut self, snap: &MediaSessionSnapshot) -> Result<(), String>;
    fn release(&mut self);
}

/// In-memory implementation used on Linux (tests) and as the app-side mirror.
#[derive(Default)]
pub struct MemoryMediaSession {
    pub last: Option<MediaSessionSnapshot>,
    pub updates: u32,
}

impl MediaSession for MemoryMediaSession {
    fn update(&mut self, snap: &MediaSessionSnapshot) -> Result<(), String> {
        self.last = Some(snap.clone());
        self.updates += 1;
        Ok(())
    }

    fn release(&mut self) {
        self.last = None;
    }
}

/// Buttons delivered by the Windows SMTC (`ButtonPressed` event), reduced to
/// the logical set Kordwin reacts to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmtcButton {
    Play,
    Pause,
    Next,
    Previous,
    Stop,
    Other,
}

/// Playback control command produced by a native integration (SMTC button,
/// tray menu or media hotkey) and applied to the player queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaCommand {
    PlayPause,
    Next,
    Previous,
}

/// Map an SMTC button press to a playback command (Play and Pause both toggle
/// — the queue state machine resolves the concrete action).
pub fn command_for_smtc_button(button: SmtcButton) -> Option<MediaCommand> {
    match button {
        SmtcButton::Play | SmtcButton::Pause => Some(MediaCommand::PlayPause),
        SmtcButton::Next => Some(MediaCommand::Next),
        SmtcButton::Previous => Some(MediaCommand::Previous),
        SmtcButton::Stop | SmtcButton::Other => None,
    }
}

/// Map a tray right-click menu action to a playback command (None for
/// window/quit actions handled separately).
pub fn command_for_tray_action(action: crate::native_shell::TrayAction) -> Option<MediaCommand> {
    use crate::native_shell::TrayAction as T;
    match action {
        T::PlayPause => Some(MediaCommand::PlayPause),
        T::Next => Some(MediaCommand::Next),
        T::Previous => Some(MediaCommand::Previous),
        T::Show | T::Quit => None,
    }
}

/// Map a native-shell global hotkey (the type carried by `PumpEvent`) to a
/// playback command.
pub fn command_for_hotkey(action: crate::native_shell::HotkeyAction) -> MediaCommand {
    use crate::native_shell::HotkeyAction as H;
    match action {
        H::PlayPause => MediaCommand::PlayPause,
        H::Next => MediaCommand::Next,
        H::Previous => MediaCommand::Previous,
    }
}

/// Global hotkey actions (media keys + Kordwin shortcuts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyAction {
    PlayPause,
    Next,
    Prev,
}

/// Default keyboard mapping (documented; Windows RegisterHotKey binds these).
/// Media keys: VK_MEDIA_PLAY_PAUSE = 0xB3, NEXT = 0xB1, PREV = 0xB0.
pub fn default_hotkeys() -> Vec<(u32, HotkeyAction)> {
    vec![
        (0xB3, HotkeyAction::PlayPause),
        (0xB1, HotkeyAction::Next),
        (0xB0, HotkeyAction::Prev),
    ]
}

/// Map a virtual-key code to an action (logic layer, unit-tested).
pub fn hotkey_action_for(vk: u32) -> Option<HotkeyAction> {
    default_hotkeys()
        .into_iter()
        .find(|(k, _)| *k == vk)
        .map(|(_, a)| a)
}

/// Tray menu entries (logic layer; the Windows tray renders these verbatim).
pub const TRAY_ACTIONS: [&str; 4] = ["显示", "播放/暂停", "下一首", "退出"];

/// Map a tray menu index to its action name (unit-tested).
pub fn tray_action_label(index: usize) -> Option<&'static str> {
    TRAY_ACTIONS.get(index).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_session_update_and_release() {
        let mut s = MemoryMediaSession::default();
        let snap = MediaSessionSnapshot {
            title: "晴天".into(),
            artists: "周杰伦".into(),
            status: Some(PlaybackStatus::Playing),
            position_secs: 30,
            duration_secs: Some(269),
        };
        s.update(&snap).unwrap();
        assert_eq!(s.updates, 1);
        assert_eq!(s.last.as_ref().unwrap().title, "晴天");
        s.release();
        assert!(s.last.is_none());
    }

    #[test]
    fn hotkey_mapping_covers_media_keys() {
        assert_eq!(hotkey_action_for(0xB3), Some(HotkeyAction::PlayPause));
        assert_eq!(hotkey_action_for(0xB1), Some(HotkeyAction::Next));
        assert_eq!(hotkey_action_for(0xB0), Some(HotkeyAction::Prev));
        assert_eq!(hotkey_action_for(0x41), None, "A is not a media key");
        assert_eq!(default_hotkeys().len(), 3);
    }

    #[test]
    fn tray_actions_are_complete() {
        assert_eq!(tray_action_label(0), Some("显示"));
        assert_eq!(tray_action_label(1), Some("播放/暂停"));
        assert_eq!(tray_action_label(2), Some("下一首"));
        assert_eq!(tray_action_label(3), Some("退出"));
        assert_eq!(tray_action_label(4), None);
    }

    #[test]
    fn smtc_button_mapping_covers_play_pause_next_prev() {
        assert_eq!(
            command_for_smtc_button(SmtcButton::Play),
            Some(MediaCommand::PlayPause)
        );
        assert_eq!(
            command_for_smtc_button(SmtcButton::Pause),
            Some(MediaCommand::PlayPause)
        );
        assert_eq!(
            command_for_smtc_button(SmtcButton::Next),
            Some(MediaCommand::Next)
        );
        assert_eq!(
            command_for_smtc_button(SmtcButton::Previous),
            Some(MediaCommand::Previous)
        );
        assert_eq!(command_for_smtc_button(SmtcButton::Stop), None);
        assert_eq!(command_for_smtc_button(SmtcButton::Other), None);
        println!("SMTC button_map play/pause->PlayPause next/prev PASS");
    }

    #[test]
    fn tray_and_hotkey_map_to_playback_commands() {
        use crate::native_shell::TrayAction as T;
        assert_eq!(
            command_for_tray_action(T::PlayPause),
            Some(MediaCommand::PlayPause)
        );
        assert_eq!(command_for_tray_action(T::Next), Some(MediaCommand::Next));
        assert_eq!(
            command_for_tray_action(T::Previous),
            Some(MediaCommand::Previous)
        );
        assert_eq!(command_for_tray_action(T::Show), None);
        assert_eq!(command_for_tray_action(T::Quit), None);
        use crate::native_shell::HotkeyAction as H;
        assert_eq!(command_for_hotkey(H::PlayPause), MediaCommand::PlayPause);
        assert_eq!(command_for_hotkey(H::Next), MediaCommand::Next);
        assert_eq!(command_for_hotkey(H::Previous), MediaCommand::Previous);
        println!("TRAY/HOTKEY -> MediaCommand mapping=PASS");
    }
}

#[cfg(windows)]
pub mod windows_impl {
    //! Real SMTC via WinRT interop (GetForWindow needs the main-window HWND;
    //! Kordwin's ShellApp passes it once the frame exists). Cross-compile
    //! verified; runtime behaviour is a G2 manual check.

    use super::{MediaSession, MediaSessionSnapshot, PlaybackStatus, SmtcButton};
    use anyhow::{anyhow, Result};
    use windows::Media::{
        MediaPlaybackType, MusicDisplayProperties, SystemMediaTransportControls,
        SystemMediaTransportControlsDisplayUpdater,
    };
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;

    /// SMTC controller bound to the main window.
    pub struct SmtcController {
        ctrl: SystemMediaTransportControls,
    }

    impl SmtcController {
        /// Attach the session-wide SMTC to the main window via interop
        /// (`ISystemMediaTransportControlsInterop::GetForWindow`). windows 0.58
        /// generates the typed interop call — no hand-written vtable needed
        /// (D21 verification; the R2 estimate was wrong in our favour).
        pub fn attach(hwnd: isize) -> Result<Self> {
            let interop: ISystemMediaTransportControlsInterop = windows::core::factory::<
                SystemMediaTransportControls,
                ISystemMediaTransportControlsInterop,
            >()
            .map_err(|e| anyhow!("SMTC factory: {e}"))?;
            let ctrl: SystemMediaTransportControls = unsafe {
                interop
                    .GetForWindow(HWND(hwnd as *mut _))
                    .map_err(|e| anyhow!("SMTC GetForWindow: {e}"))?
            };
            // Enable flags are best-effort here; update() surfaces real errors.
            let _ = ctrl.SetIsEnabled(true);
            let _ = ctrl.SetIsPlayEnabled(true);
            let _ = ctrl.SetIsPauseEnabled(true);
            let _ = ctrl.SetIsNextEnabled(true);
            let _ = ctrl.SetIsPreviousEnabled(true);
            Ok(Self { ctrl })
        }

        /// Attach to the main window and subscribe to `ButtonPressed`,
        /// forwarding Play/Pause/Next/Previous/Stop to `tx` as logical
        /// [`SmtcButton`] events (the UI thread maps them to playback
        /// commands via `command_for_smtc_button`).
        pub fn attach_with_events(
            hwnd: isize,
            tx: std::sync::mpsc::Sender<SmtcButton>,
        ) -> Result<Self> {
            let c = Self::attach(hwnd)?;
            c.subscribe_buttons(tx)?;
            Ok(c)
        }

        /// Subscribe to `ButtonPressed` on an existing controller instance.
        pub fn subscribe_buttons(&self, tx: std::sync::mpsc::Sender<SmtcButton>) -> Result<()> {
            use windows::Foundation::TypedEventHandler;
            use windows::Media::{
                SystemMediaTransportControls as S, SystemMediaTransportControlsButton as WinBtn,
                SystemMediaTransportControlsButtonPressedEventArgs as Args,
            };
            let handler = TypedEventHandler::<S, Args>::new(move |_sender, args| {
                if let Some(args) = args.as_ref() {
                    if let Ok(btn) = args.Button() {
                        let mapped = match btn {
                            WinBtn::Play => SmtcButton::Play,
                            WinBtn::Pause => SmtcButton::Pause,
                            WinBtn::Next => SmtcButton::Next,
                            WinBtn::Previous => SmtcButton::Previous,
                            WinBtn::Stop => SmtcButton::Stop,
                            _ => SmtcButton::Other,
                        };
                        let _ = tx.send(mapped);
                    }
                }
                Ok(())
            });
            self.ctrl
                .ButtonPressed(&handler)
                .map_err(|e| anyhow!("SMTC ButtonPressed: {e}"))?;
            Ok(())
        }

        /// Attach from an externally-provided SMTC instance (dependency
        /// injection for tests / host-provided controls).
        pub fn from_existing(ctrl: SystemMediaTransportControls) -> Self {
            // Enable flags are best-effort here; update() surfaces real errors.
            let _ = ctrl.SetIsEnabled(true);
            let _ = ctrl.SetIsPlayEnabled(true);
            let _ = ctrl.SetIsPauseEnabled(true);
            let _ = ctrl.SetIsNextEnabled(true);
            let _ = ctrl.SetIsPreviousEnabled(true);
            Self { ctrl }
        }
    }

    impl MediaSession for SmtcController {
        fn update(&mut self, snap: &MediaSessionSnapshot) -> Result<(), String> {
            #[inline]
            fn s<E: std::fmt::Display>(e: E) -> String {
                e.to_string()
            }
            let updater: SystemMediaTransportControlsDisplayUpdater =
                self.ctrl.DisplayUpdater().map_err(s)?;
            updater.SetType(MediaPlaybackType::Music).map_err(s)?;
            let music: MusicDisplayProperties = updater.MusicProperties().map_err(s)?;
            music
                .SetTitle(&windows::core::HSTRING::from(&snap.title))
                .map_err(s)?;
            music
                .SetArtist(&windows::core::HSTRING::from(&snap.artists))
                .map_err(s)?;
            let status = match snap.status.unwrap_or(PlaybackStatus::Stopped) {
                PlaybackStatus::Playing => windows::Media::MediaPlaybackStatus::Playing,
                PlaybackStatus::Paused => windows::Media::MediaPlaybackStatus::Paused,
                PlaybackStatus::Stopped => windows::Media::MediaPlaybackStatus::Stopped,
            };
            self.ctrl.SetPlaybackStatus(status).map_err(s)
        }

        fn release(&mut self) {
            let _ = self.ctrl.SetIsEnabled(false);
        }
    }
}
