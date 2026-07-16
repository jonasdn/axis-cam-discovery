use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gio, glib};

use crate::window::AxisCamFinderWindow;

const APP_ID: &str = "org.threetimestwo.AxisCamFinder";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct AxisCamFinderApplication;

    #[glib::object_subclass]
    impl ObjectSubclass for AxisCamFinderApplication {
        const NAME: &'static str = "AxisCamFinderApplication";
        type Type = super::AxisCamFinderApplication;
        type ParentType = adw::Application;
    }

    impl ObjectImpl for AxisCamFinderApplication {}
    impl ApplicationImpl for AxisCamFinderApplication {
        fn activate(&self) {
            self.parent_activate();
            let app = self.obj();
            let window = if let Some(window) = app.active_window() {
                window
            } else {
                AxisCamFinderWindow::new(&*app).upcast()
            };
            window.present();
        }
    }
    impl GtkApplicationImpl for AxisCamFinderApplication {}
    impl AdwApplicationImpl for AxisCamFinderApplication {}
}

glib::wrapper! {
    pub struct AxisCamFinderApplication(ObjectSubclass<imp::AxisCamFinderApplication>)
        @extends adw::Application, gtk::Application, gio::Application,
        @implements gio::ActionMap, gio::ActionGroup;
}

impl Default for AxisCamFinderApplication {
    fn default() -> Self {
        glib::Object::builder()
            .property("application-id", APP_ID)
            .property("flags", gio::ApplicationFlags::empty())
            .build()
    }
}

impl AxisCamFinderApplication {
    pub fn run(&self) -> glib::ExitCode {
        self.setup_actions();
        ApplicationExtManual::run(self)
    }

    fn setup_actions(&self) {
        let quit = gio::ActionEntry::builder("quit")
            .activate(|app: &Self, _, _| app.quit())
            .build();
        let about = gio::ActionEntry::builder("about")
            .activate(|app: &Self, _, _| app.show_about())
            .build();
        self.add_action_entries([quit, about]);
        self.set_accels_for_action("app.quit", &["<Ctrl>Q"]);
    }

    fn show_about(&self) {
        let about = adw::AboutDialog::builder()
            .application_name("Axis Cam Finder")
            .application_icon(APP_ID)
            .version(APP_VERSION)
            .developer_name("Axis Cam Finder contributors")
            .license_type(gtk::License::Gpl30)
            .comments(
                "Discover Axis network cameras and video encoders on your \
                 local network.\n\nAxis Cam Finder is an independent, \
                 community-developed application. It is not affiliated \
                 with, endorsed by, or sponsored by Axis Communications AB.",
            )
            .build();

        if let Some(window) = self.active_window() {
            about.present(Some(&window));
        }
    }
}
