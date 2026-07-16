cargo_build_script = meson.project_source_root() / 'build-aux' / 'cargo-build.sh'
cargo_target_dir = meson.project_build_root() / 'cargo-target'
profile = get_option('buildtype') == 'release' ? 'release' : 'debug'

custom_target(
  'cargo-build',
  build_by_default: true,
  build_always_stale: true,
  console: true,
  output: meson.project_name(),
  install: true,
  install_dir: get_option('bindir'),
  command: [
    cargo_build_script,
    cargo_target_dir,
    profile,
    '@OUTPUT@',
    meson.project_source_root() / 'Cargo.toml',
  ],
)
