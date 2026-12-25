//! Fork-specific desktop identity.
//!
//! On Windows this checkout builds as **Hex Enhance**, a side-by-side fork
//! with its own local data, runtime locks, startup registration, resources,
//! and update policy. Other platforms keep the upstream Hex identity.

/// Whether this build is the separate Windows Hex Enhance app.
pub(crate) const WINDOWS_ENHANCE: bool = cfg!(windows);

/// The name shown in the window, tray, executable metadata, and startup entry.
pub(crate) const APP_NAME: &str = if WINDOWS_ENHANCE {
    "Hex Enhance"
} else {
    "Hex"
};

/// The lowercase identity used for local folders, tray registration, and files.
pub(crate) const APP_ID: &str = if WINDOWS_ENHANCE {
    "hex-enhance"
} else {
    "hex"
};

/// The per-user name used for the interactive-session single-instance event.
pub(crate) const INSTANCE_EVENT: &str = if WINDOWS_ENHANCE {
    r"Local\xenstar.hex-enhance.app"
} else {
    r"Local\anomaly.hex.app"
};

/// The HKCU Run value name, kept separate from the official Hex registration.
pub(crate) const STARTUP_VALUE_NAME: &str = APP_NAME;

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn windows_fork_has_its_own_identity_and_instance_event() {
        assert_eq!(APP_NAME, "Hex Enhance");
        assert_eq!(APP_ID, "hex-enhance");
        assert_eq!(STARTUP_VALUE_NAME, "Hex Enhance");
        assert_eq!(INSTANCE_EVENT, r"Local\xenstar.hex-enhance.app");
        assert_ne!(INSTANCE_EVENT, r"Local\anomaly.hex.app");
    }
}
