mod application;
mod discovery;
mod models;
mod window;

use application::AxisCamFinderApplication;
use gtk::glib;

fn main() -> glib::ExitCode {
    gtk::init().expect("failed to initialize GTK");
    adw::init().expect("failed to initialize libadwaita");

    let app = AxisCamFinderApplication::default();
    app.run()
}
