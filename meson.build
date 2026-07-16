project('axis-cam-finder', 'rust',
  version: '0.1.0',
  meson_version: '>= 0.62.0',
)

application_id = 'org.threetimestwo.AxisCamFinder'

dependency('gtk4', version: '>= 4.10')
dependency('libadwaita-1', version: '>= 1.5')

gnome = import('gnome')

subdir('data')
subdir('src')

gnome.post_install(
  gtk_update_icon_cache: true,
  update_desktop_database: true,
)
