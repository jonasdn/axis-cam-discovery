use std::cell::RefCell;

use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

use crate::discovery::DiscoveredDevice;

mod imp {
    use super::*;

    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::AxisDevice)]
    pub struct AxisDevice {
        #[property(get, set)]
        pub name: RefCell<String>,
        #[property(get, set)]
        pub model: RefCell<String>,
        #[property(get, set)]
        pub ip: RefCell<String>,
        #[property(get, set)]
        pub mac: RefCell<String>,
        #[property(get, set, name = "presentation-url")]
        pub presentation_url: RefCell<String>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AxisDevice {
        const NAME: &'static str = "AxisDevice";
        type Type = super::AxisDevice;
    }

    #[glib::derived_properties]
    impl ObjectImpl for AxisDevice {}
}

glib::wrapper! {
    pub struct AxisDevice(ObjectSubclass<imp::AxisDevice>);
}

impl AxisDevice {
    pub fn new(device: &DiscoveredDevice) -> Self {
        glib::Object::builder()
            .property("name", &device.name)
            .property("model", &device.model)
            .property("ip", device.ip.to_string())
            .property("mac", &device.mac)
            .property("presentation-url", &device.presentation_url)
            .build()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;

    #[test]
    fn round_trips_discovered_device_fields() {
        let discovered = DiscoveredDevice {
            name: "AXIS P3225-LV".into(),
            model: "P3225-LV".into(),
            ip: "192.0.2.10".parse::<IpAddr>().unwrap(),
            mac: "ACCC8E123456".into(),
            presentation_url: "http://192.0.2.10/".into(),
        };
        let device = AxisDevice::new(&discovered);
        assert_eq!(device.name(), "AXIS P3225-LV");
        assert_eq!(device.model(), "P3225-LV");
        assert_eq!(device.ip(), "192.0.2.10");
        assert_eq!(device.mac(), "ACCC8E123456");
        assert_eq!(device.presentation_url(), "http://192.0.2.10/");
    }
}
