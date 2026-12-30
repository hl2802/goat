//! Capability matrix for Windows Quick Controls and documented `ms-settings:` fallbacks.

/// Windows Location privacy settings URI (used when Wi-Fi scan requires location access).
pub const LOCATION_SETTINGS_URI: &str = "ms-settings:privacy-location";

/// Every Quick Controls capability tracked by GOAT.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControlKind {
    Wifi,
    Bluetooth,
    Brightness,
    Volume,
    Mic,
    EnergySaver,
    NightLight,
    Nearby,
    Hotspot,
    Airplane,
    LiveCaptions,
    Cast,
    Project,
    Accessibility,
}

impl ControlKind {
    pub const ALL: [ControlKind; 14] = [
        ControlKind::Wifi,
        ControlKind::Bluetooth,
        ControlKind::Brightness,
        ControlKind::Volume,
        ControlKind::Mic,
        ControlKind::EnergySaver,
        ControlKind::NightLight,
        ControlKind::Nearby,
        ControlKind::Hotspot,
        ControlKind::Airplane,
        ControlKind::LiveCaptions,
        ControlKind::Cast,
        ControlKind::Project,
        ControlKind::Accessibility,
    ];

    pub const fn index(self) -> usize {
        match self {
            ControlKind::Wifi => 0,
            ControlKind::Bluetooth => 1,
            ControlKind::Brightness => 2,
            ControlKind::Volume => 3,
            ControlKind::Mic => 4,
            ControlKind::EnergySaver => 5,
            ControlKind::NightLight => 6,
            ControlKind::Nearby => 7,
            ControlKind::Hotspot => 8,
            ControlKind::Airplane => 9,
            ControlKind::LiveCaptions => 10,
            ControlKind::Cast => 11,
            ControlKind::Project => 12,
            ControlKind::Accessibility => 13,
        }
    }

    /// Documented Windows Settings (`ms-settings:`) URI for this control.
    pub const fn fallback_uri(self) -> &'static str {
        match self {
            ControlKind::Wifi => "ms-settings:network-wifi",
            ControlKind::Bluetooth => "ms-settings:bluetooth",
            ControlKind::Brightness => "ms-settings:display",
            ControlKind::Volume | ControlKind::Mic => "ms-settings:sound",
            ControlKind::EnergySaver => "ms-settings:batterysaver",
            ControlKind::NightLight => "ms-settings:nightlight",
            ControlKind::Nearby => "ms-settings:nearbysharing",
            ControlKind::Hotspot => "ms-settings:network-mobilehotspot",
            ControlKind::Airplane => "ms-settings:network-airplanemode",
            ControlKind::LiveCaptions => "ms-settings:easeofaccess-closedcaptions",
            ControlKind::Cast => "ms-settings-connectabledevices:devicediscovery",
            ControlKind::Project => "ms-settings:display",
            ControlKind::Accessibility => "ms-settings:easeofaccess",
        }
    }
}

/// Support state of a control on the current PC / Windows build / package mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapabilityStatus {
    Supported,
    Limited(&'static str),
    FallbackSettings(&'static str),
    Unavailable(&'static str),
}

impl CapabilityStatus {
    pub const fn is_available(self) -> bool {
        matches!(self, Self::Supported | Self::Limited(_))
    }

    pub const fn fallback_uri(self) -> Option<&'static str> {
        match self {
            Self::FallbackSettings(uri) => Some(uri),
            _ => None,
        }
    }

    pub const fn reason(self) -> Option<&'static str> {
        match self {
            Self::Limited(r) | Self::Unavailable(r) => Some(r),
            Self::Supported | Self::FallbackSettings(_) => None,
        }
    }
}

/// Runtime probe inputs used to derive a [`CapabilityMatrix`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CapabilityProbe {
    pub wifi: Option<bool>,
    pub wifi_location_blocked: bool,
    pub bluetooth: Option<bool>,
    pub brightness: bool,
    pub audio: bool,
    pub mic: bool,
    pub energy_saver: Option<bool>,
    pub night_light: Option<bool>,
    pub nearby: Option<bool>,
    pub hotspot: Option<bool>,
    pub airplane: Option<bool>,
    pub live_captions: bool,
    pub project: bool,
    pub store_packaged: bool,
}

/// Per-control capability table and `ms-settings:` fallback routing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityMatrix {
    entries: Box<[CapabilityStatus; ControlKind::ALL.len()]>,
}

impl Default for CapabilityMatrix {
    fn default() -> Self {
        Self::from_probe(&CapabilityProbe::default())
    }
}

impl CapabilityMatrix {
    pub fn from_probe(probe: &CapabilityProbe) -> Self {
        let mut entries = [CapabilityStatus::Unavailable("Not probed"); ControlKind::ALL.len()];
        entries[ControlKind::Wifi.index()] = match (probe.wifi, probe.wifi_location_blocked) {
            (None, _) => CapabilityStatus::Unavailable("No Wi-Fi adapter"),
            (Some(_), true) => CapabilityStatus::Limited("Location access required to list networks"),
            (Some(_), false) => CapabilityStatus::Supported,
        };
        entries[ControlKind::Bluetooth.index()] = if probe.bluetooth.is_some() {
            CapabilityStatus::Supported
        } else {
            CapabilityStatus::Unavailable("No Bluetooth adapter")
        };
        entries[ControlKind::Brightness.index()] = if probe.brightness {
            CapabilityStatus::Supported
        } else {
            CapabilityStatus::FallbackSettings(ControlKind::Brightness.fallback_uri())
        };
        entries[ControlKind::Volume.index()] = if probe.audio {
            CapabilityStatus::Supported
        } else {
            CapabilityStatus::Unavailable("No audio output device")
        };
        entries[ControlKind::Mic.index()] = if probe.mic {
            CapabilityStatus::Supported
        } else {
            CapabilityStatus::Unavailable("No microphone device")
        };
        entries[ControlKind::EnergySaver.index()] = if probe.energy_saver.is_some() {
            CapabilityStatus::Supported
        } else {
            CapabilityStatus::FallbackSettings(ControlKind::EnergySaver.fallback_uri())
        };
        entries[ControlKind::NightLight.index()] = if probe.night_light.is_some() {
            CapabilityStatus::Supported
        } else {
            CapabilityStatus::FallbackSettings(ControlKind::NightLight.fallback_uri())
        };
        entries[ControlKind::Nearby.index()] = match (probe.nearby, probe.store_packaged) {
            (None, _) => CapabilityStatus::FallbackSettings(ControlKind::Nearby.fallback_uri()),
            (Some(_), true) => CapabilityStatus::Limited("Store package bridges registry via Windows Settings"),
            (Some(_), false) => CapabilityStatus::Supported,
        };
        entries[ControlKind::Hotspot.index()] = if probe.hotspot.is_some() {
            CapabilityStatus::Supported
        } else {
            CapabilityStatus::FallbackSettings(ControlKind::Hotspot.fallback_uri())
        };
        entries[ControlKind::Airplane.index()] = if probe.airplane.is_some() {
            CapabilityStatus::Supported
        } else {
            CapabilityStatus::FallbackSettings(ControlKind::Airplane.fallback_uri())
        };
        entries[ControlKind::LiveCaptions.index()] = if probe.live_captions && !probe.store_packaged {
            CapabilityStatus::Supported
        } else {
            CapabilityStatus::FallbackSettings(ControlKind::LiveCaptions.fallback_uri())
        };
        entries[ControlKind::Cast.index()] = CapabilityStatus::Limited("Opens Windows Cast flyout");
        entries[ControlKind::Project.index()] = if probe.project {
            CapabilityStatus::Supported
        } else {
            CapabilityStatus::FallbackSettings(ControlKind::Project.fallback_uri())
        };
        entries[ControlKind::Accessibility.index()] = CapabilityStatus::Supported;
        Self { entries: Box::new(entries) }
    }

    pub fn status(&self, kind: ControlKind) -> CapabilityStatus {
        self.entries[kind.index()]
    }

    pub fn set(&mut self, kind: ControlKind, status: CapabilityStatus) {
        self.entries[kind.index()] = status;
    }

    pub fn mark_fallback(&mut self, kind: ControlKind) {
        self.entries[kind.index()] = CapabilityStatus::FallbackSettings(kind.fallback_uri());
    }

    pub fn fallback_uri(&self, kind: ControlKind) -> &'static str {
        match self.entries[kind.index()] {
            CapabilityStatus::FallbackSettings(uri) => uri,
            _ => kind.fallback_uri(),
        }
    }

    pub const fn location_uri(&self) -> &'static str {
        LOCATION_SETTINGS_URI
    }

    pub fn iter(&self) -> impl Iterator<Item = (ControlKind, CapabilityStatus)> + '_ {
        ControlKind::ALL.into_iter().map(|k| (k, self.status(k)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_control_has_exact_documented_ms_settings_uri() {
        assert_eq!(ControlKind::Wifi.fallback_uri(), "ms-settings:network-wifi");
        assert_eq!(ControlKind::Bluetooth.fallback_uri(), "ms-settings:bluetooth");
        assert_eq!(ControlKind::Brightness.fallback_uri(), "ms-settings:display");
        assert_eq!(ControlKind::Volume.fallback_uri(), "ms-settings:sound");
        assert_eq!(ControlKind::Mic.fallback_uri(), "ms-settings:sound");
        assert_eq!(ControlKind::EnergySaver.fallback_uri(), "ms-settings:batterysaver");
        assert_eq!(ControlKind::NightLight.fallback_uri(), "ms-settings:nightlight");
        assert_eq!(ControlKind::Nearby.fallback_uri(), "ms-settings:nearbysharing");
        assert_eq!(ControlKind::Hotspot.fallback_uri(), "ms-settings:network-mobilehotspot");
        assert_eq!(ControlKind::Airplane.fallback_uri(), "ms-settings:network-airplanemode");
        assert_eq!(ControlKind::LiveCaptions.fallback_uri(), "ms-settings:easeofaccess-closedcaptions");
        assert_eq!(ControlKind::Cast.fallback_uri(), "ms-settings-connectabledevices:devicediscovery");
        assert_eq!(ControlKind::Project.fallback_uri(), "ms-settings:display");
        assert_eq!(ControlKind::Accessibility.fallback_uri(), "ms-settings:easeofaccess");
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
        assert!(matches!(matrix.status(ControlKind::Bluetooth), CapabilityStatus::Unavailable(_)));
        assert_eq!(matrix.status(ControlKind::Brightness), CapabilityStatus::FallbackSettings("ms-settings:display"));
        assert_eq!(matrix.status(ControlKind::EnergySaver), CapabilityStatus::FallbackSettings("ms-settings:batterysaver"));
        assert_eq!(matrix.status(ControlKind::LiveCaptions), CapabilityStatus::FallbackSettings("ms-settings:easeofaccess-closedcaptions"));
        assert!(matches!(matrix.status(ControlKind::Nearby), CapabilityStatus::Limited(_)));
        assert_eq!(matrix.status(ControlKind::Volume), CapabilityStatus::Supported);
        assert_eq!(matrix.location_uri(), "ms-settings:privacy-location");

        matrix.mark_fallback(ControlKind::NightLight);
        assert_eq!(matrix.fallback_uri(ControlKind::NightLight), "ms-settings:nightlight");
        assert!(!matrix.status(ControlKind::NightLight).is_available());
    }
}
