# Axis Cam Finder

Finds Axis network cameras and video encoders on your LAN using SSDP,
mDNS/Bonjour, and an ARP-based MAC vendor sweep, and opens a device's web
interface on activation.

Independent, community-developed application. Not affiliated with,
endorsed by, or sponsored by Axis Communications AB.

![Main window](screenshots/main-window.png)

## Building

Requires GTK4 (>= 4.10) and libadwaita (>= 1.5) development files, plus a
Rust toolchain.

```
cargo build
cargo test
cargo run
```

Or via Meson:

```
meson setup builddir
meson compile -C builddir
meson test -C builddir
```

## Flatpak

```
flatpak-builder --user --install --force-clean builddir-flatpak \
  build-aux/flatpak/org.threetimestwo.AxisCamFinder.json
flatpak run org.threetimestwo.AxisCamFinder
```

## License

GPL-3.0-or-later, see [LICENSE](LICENSE).
