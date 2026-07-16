use std::time::Duration;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gio, glib};

use crate::discovery::{self, DiscoveredDevice};
use crate::models::AxisDevice;

mod imp {
    use super::*;
    use std::cell::OnceCell;

    #[derive(Default)]
    pub struct AxisCamFinderWindow {
        pub device_list: OnceCell<gio::ListStore>,
        pub filter_model: OnceCell<gtk::FilterListModel>,
        pub stack: OnceCell<gtk::Stack>,
        pub refresh_button: OnceCell<gtk::Button>,
        pub window_title: OnceCell<adw::WindowTitle>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AxisCamFinderWindow {
        const NAME: &'static str = "AxisCamFinderWindow";
        type Type = super::AxisCamFinderWindow;
        type ParentType = adw::ApplicationWindow;
    }

    impl ObjectImpl for AxisCamFinderWindow {
        fn constructed(&self) {
            self.parent_constructed();
            let window = self.obj();
            window.setup_ui();
            window.setup_actions();
            window.start_scan();
        }
    }

    impl WidgetImpl for AxisCamFinderWindow {}
    impl WindowImpl for AxisCamFinderWindow {}
    impl ApplicationWindowImpl for AxisCamFinderWindow {}
    impl AdwApplicationWindowImpl for AxisCamFinderWindow {}
}

glib::wrapper! {
    pub struct AxisCamFinderWindow(ObjectSubclass<imp::AxisCamFinderWindow>)
        @extends adw::ApplicationWindow, gtk::ApplicationWindow, gtk::Window, gtk::Widget,
        @implements gio::ActionMap, gio::ActionGroup, gtk::Root, gtk::Native,
                    gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
}

const EMPTY_PAGE: &str = "empty";
const LIST_PAGE: &str = "list";

impl AxisCamFinderWindow {
    pub fn new(app: &impl IsA<gtk::Application>) -> Self {
        glib::Object::builder().property("application", app).build()
    }

    fn setup_ui(&self) {
        let device_list = gio::ListStore::new::<AxisDevice>();
        self.imp()
            .device_list
            .set(device_list.clone())
            .expect("device_list set once");

        let search_entry = gtk::SearchEntry::builder()
            .placeholder_text("Filter by MAC address prefix")
            .build();

        let column_view = self.build_column_view(&device_list, &search_entry);

        let empty_page = adw::StatusPage::builder()
            .icon_name("network-wireless-symbolic")
            .title("No Devices Found")
            .description("Click Refresh to scan your network for Axis devices.")
            .build();

        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&column_view)
            .build();

        let stack = gtk::Stack::new();
        stack.add_named(&empty_page, Some(EMPTY_PAGE));
        stack.add_named(&scrolled, Some(LIST_PAGE));
        stack.set_visible_child_name(EMPTY_PAGE);
        self.imp().stack.set(stack.clone()).expect("stack set once");

        let refresh_button = gtk::Button::from_icon_name("view-refresh-symbolic");
        refresh_button.set_tooltip_text(Some("Scan for Axis devices"));
        refresh_button.set_action_name(Some("win.refresh"));
        self.imp()
            .refresh_button
            .set(refresh_button.clone())
            .expect("refresh_button set once");

        let window_title = adw::WindowTitle::new("Axis Cam Finder", "");
        self.imp()
            .window_title
            .set(window_title.clone())
            .expect("window_title set once");

        let header_bar = adw::HeaderBar::new();
        header_bar.set_title_widget(Some(&window_title));
        header_bar.pack_start(&refresh_button);
        header_bar.pack_end(&search_entry);

        let toolbar_view = adw::ToolbarView::new();
        toolbar_view.add_top_bar(&header_bar);
        toolbar_view.set_content(Some(&stack));

        self.set_title(Some("Axis Cam Finder"));
        self.set_default_size(640, 420);
        self.set_content(Some(&toolbar_view));
    }

    fn build_column_view(
        &self,
        device_list: &gio::ListStore,
        search_entry: &gtk::SearchEntry,
    ) -> gtk::ColumnView {
        let filter_entry = search_entry.clone();
        let mac_filter = gtk::CustomFilter::new(move |obj| {
            let query = filter_entry.text().to_uppercase();
            if query.is_empty() {
                return true;
            }
            obj.downcast_ref::<AxisDevice>()
                .is_some_and(|device| device.mac().to_uppercase().starts_with(&query))
        });

        let filter_model = gtk::FilterListModel::new(Some(device_list.clone()), Some(mac_filter.clone()));
        self.imp()
            .filter_model
            .set(filter_model.clone())
            .expect("filter_model set once");

        let window = self.clone();
        let device_list_for_count = device_list.clone();
        filter_model.connect_items_changed(move |model, _, _, _| {
            window.update_device_count(&device_list_for_count, model);
        });

        let selection = gtk::SingleSelection::new(Some(filter_model));

        let column_view = gtk::ColumnView::builder()
            .model(&selection)
            .show_row_separators(true)
            .build();

        column_view.append_column(&text_column("Name", "name"));
        column_view.append_column(&text_column("IP Address", "ip"));
        column_view.append_column(&text_column("MAC Address", "mac"));

        let window = self.clone();
        column_view.connect_activate(move |view, position| {
            let Some(model) = view.model() else { return };
            let Some(device) = model
                .item(position)
                .and_downcast::<AxisDevice>()
            else {
                return;
            };
            window.open_device(&device);
        });

        search_entry.connect_search_changed(move |_| {
            mac_filter.changed(gtk::FilterChange::Different);
        });

        column_view
    }

    fn update_device_count(&self, device_list: &gio::ListStore, filter_model: &gtk::FilterListModel) {
        let total = device_list.n_items();
        let shown = filter_model.n_items();
        let title = self
            .imp()
            .window_title
            .get()
            .expect("window_title initialized");
        let plural = if total == 1 { "" } else { "s" };
        let subtitle = if shown == total {
            format!("{total} device{plural} found")
        } else {
            format!("{shown} of {total} device{plural} shown")
        };
        title.set_subtitle(&subtitle);
    }

    fn open_device(&self, device: &AxisDevice) {
        let uri = device.presentation_url();
        let launcher = gtk::UriLauncher::new(&uri);
        launcher.launch(Some(self), gio::Cancellable::NONE, move |result| {
            if let Err(e) = result {
                eprintln!("axis-cam-finder: failed to open {uri}: {e}");
            }
        });
    }

    fn setup_actions(&self) {
        let refresh = gio::SimpleAction::new("refresh", None);
        let window = self.clone();
        refresh.connect_activate(move |_, _| window.start_scan());
        self.add_action(&refresh);
    }

    fn start_scan(&self) {
        self.set_scanning(true);

        let device_list = self.imp().device_list.get().expect("device_list initialized");
        device_list.remove_all();
        let stack = self.imp().stack.get().expect("stack initialized");
        stack.set_visible_child_name(EMPTY_PAGE);
        let filter_model = self
            .imp()
            .filter_model
            .get()
            .expect("filter_model initialized");
        self.update_device_count(device_list, filter_model);

        let (tx, rx) = async_channel::unbounded();
        std::thread::spawn(move || {
            discovery::run_discovery(Duration::from_secs(7), tx);
        });

        let window = self.clone();
        glib::spawn_future_local(async move {
            // Devices trickle in as each discovery source finds them rather
            // than waiting for the whole scan to finish.
            while let Ok(device) = rx.recv().await {
                window.upsert_device(device);
            }
            window.set_scanning(false);
        });
    }

    /// Inserts a newly-found device, or updates it in place if a row with
    /// the same MAC already exists (devices are deduplicated by MAC before
    /// reaching this channel, so this is mostly a safety net).
    fn upsert_device(&self, device: DiscoveredDevice) {
        let device_list = self.imp().device_list.get().expect("device_list initialized");
        let mac = device.mac.to_uppercase();
        let existing = (0..device_list.n_items()).find(|&i| {
            device_list
                .item(i)
                .and_downcast::<AxisDevice>()
                .is_some_and(|d| d.mac().to_uppercase() == mac)
        });

        match existing {
            Some(position) => {
                if let Some(existing) = device_list.item(position).and_downcast::<AxisDevice>() {
                    existing.set_name(device.name.as_str());
                    existing.set_model(device.model.as_str());
                    existing.set_ip(device.ip.to_string());
                    existing.set_presentation_url(device.presentation_url.as_str());
                }
            }
            None => device_list.append(&AxisDevice::new(&device)),
        }

        let stack = self.imp().stack.get().expect("stack initialized");
        stack.set_visible_child_name(LIST_PAGE);

        let filter_model = self
            .imp()
            .filter_model
            .get()
            .expect("filter_model initialized");
        self.update_device_count(device_list, filter_model);
    }

    fn set_scanning(&self, scanning: bool) {
        let button = self
            .imp()
            .refresh_button
            .get()
            .expect("refresh_button initialized");
        button.set_sensitive(!scanning);
        if scanning {
            let spinner = gtk::Spinner::new();
            spinner.start();
            button.set_child(Some(&spinner));
        } else {
            let icon = gtk::Image::from_icon_name("view-refresh-symbolic");
            button.set_child(Some(&icon));
        }
    }
}

fn text_column(title: &str, property: &'static str) -> gtk::ColumnViewColumn {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, list_item| {
        let label = gtk::Label::builder().xalign(0.0).build();
        list_item
            .downcast_ref::<gtk::ListItem>()
            .expect("list item")
            .set_child(Some(&label));
    });
    factory.connect_bind(move |_, list_item| {
        let list_item = list_item.downcast_ref::<gtk::ListItem>().expect("list item");
        let label = list_item
            .child()
            .and_downcast::<gtk::Label>()
            .expect("label child");
        list_item
            .property_expression("item")
            .chain_property::<AxisDevice>(property)
            .bind(&label, "label", gtk::Widget::NONE);
    });

    gtk::ColumnViewColumn::builder()
        .title(title)
        .factory(&factory)
        .expand(true)
        .build()
}
