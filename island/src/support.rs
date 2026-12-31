//! Features that some PCs or Windows builds don't offer: a control shows
//! greyed out with the reason instead of breaking.

pub use goat_sync::{
    CapabilityMatrix, CapabilityProbe, CapabilityStatus, ControlKind, LOCATION_SETTINGS_URI,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Support<T> {
    Available(T),
    Unsupported(String),
}

/// Runs an OS call; a failure becomes `Unsupported` (and is logged).
pub fn guard<T>(f: impl FnOnce() -> windows::core::Result<T>) -> Support<T> {
    match f() {
        Ok(v) => Support::Available(v),
        Err(e) => {
            crate::log::debug(&format!("unsupported: {:#010x} {}", e.code().0, e.message()));
            Support::Unsupported(crate::i18n::tr("Not supported on this Windows build").into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::E_NOTIMPL;

    #[test]
    fn guard_maps_error_to_unsupported_with_message() {
        let r: Support<u8> = guard(|| Err(windows::core::Error::from_hresult(E_NOTIMPL)));
        assert_eq!(r, Support::Unsupported("Not supported on this Windows build".into()));
        assert_eq!(guard(|| Ok(5u8)), Support::Available(5));
    }

    #[test]
    fn capability_matrix_maps_every_control_and_ms_settings_uri() {
        assert_eq!(ControlKind::Wifi.fallback_uri(), "ms-settings:network-wifi");
        assert_eq!(LOCATION_SETTINGS_URI, "ms-settings:privacy-location");

        let mut matrix = CapabilityMatrix::from_probe(&CapabilityProbe {
            wifi: Some(true),
            wifi_location_blocked: true,
            energy_saver: None,
            live_captions: true,
            store_packaged: true,
            ..Default::default()
        });
        assert!(matches!(matrix.status(ControlKind::Wifi), CapabilityStatus::Limited(_)));
        assert_eq!(matrix.status(ControlKind::EnergySaver), CapabilityStatus::FallbackSettings("ms-settings:batterysaver"));
        matrix.mark_fallback(ControlKind::Nearby);
        assert_eq!(matrix.fallback_uri(ControlKind::Nearby), "ms-settings:nearbysharing");
    }
}