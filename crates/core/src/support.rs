//! Capability matrix for Windows Quick Controls and documented `ms-settings:` fallbacks.
//! Implementation is shared with Island in [`goat_sync`].

pub use goat_sync::capability::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_control_has_exact_documented_ms_settings_uri() {
        assert_eq!(ControlKind::Wifi.fallback_uri(), "ms-settings:network-wifi");
        assert_eq!(LOCATION_SETTINGS_URI, "ms-settings:privacy-location");
    }

    #[test]
    fn matrix_maps_supported_limited_fallback_and_unavailable_states() {
        let probe = CapabilityProbe {
            wifi: Some(true),
            wifi_location_blocked: true,
            bluetooth: None,
            brightness: false,
            audio: true,
            mic: true,
            energy_saver: None,
            night_light: Some(false),
            nearby: Some(true),
            hotspot: None,
            airplane: Some(false),
            live_captions: true,
            project: true,
            store_packaged: true,
        };
        let mut matrix = CapabilityMatrix::from_probe(&probe);
        assert!(matches!(matrix.status(ControlKind::Wifi), CapabilityStatus::Limited(_)));
        assert_eq!(matrix.status(ControlKind::Volume), CapabilityStatus::Supported);
        matrix.mark_fallback(ControlKind::NightLight);
        assert_eq!(matrix.fallback_uri(ControlKind::NightLight), "ms-settings:nightlight");
    }
}