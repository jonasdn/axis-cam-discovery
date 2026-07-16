install_data(
  'org.threetimestwo.AxisCamFinder.desktop',
  install_dir: get_option('datadir') / 'applications',
)

desktop_file_validate = find_program('desktop-file-validate', required: false)
if desktop_file_validate.found()
  test(
    'validate-desktop',
    desktop_file_validate,
    args: [meson.current_source_dir() / 'org.threetimestwo.AxisCamFinder.desktop'],
  )
endif

install_data(
  'org.threetimestwo.AxisCamFinder.metainfo.xml',
  install_dir: get_option('datadir') / 'metainfo',
)

# Not wired up as an automatic test: appstreamcli's strict mode currently
# warns about a missing homepage `<url>`, which would require fabricating a
# URL for a project with no public repo yet. Run it manually once one exists:
#   appstreamcli validate --no-net --explain data/org.threetimestwo.AxisCamFinder.metainfo.xml

subdir('icons')
