# Accessibility

We want c16an JSON Viewer to be usable by as many people as possible, including people who rely on
the keyboard, high contrast or assistive technologies.

## Current support

- **Keyboard:** the main actions (open, search, find all, expand/collapse, copy path) have keyboard
  shortcuts; the full list is in the app's *Shortcuts* window.
- **Themes:** light and dark themes.
- **Languages:** interface in Vietnamese, English, Korean and Chinese.
- **Command line:** every read operation (`index`, `get`…) is also available from the CLI, which
  works with screen readers and terminal tools.

## Supported environments

- Windows 10/11 and Linux (x86-64), the platforms tested in CI
- Fonts are bundled, so CJK and Vietnamese text render without system fonts

## Known limitations

- The GUI is built with egui (immediate-mode). **Screen-reader support in the GUI has not been
  verified yet**; use the CLI as an alternative in the meantime.
- Font size follows the app's own scaling, not the operating-system text-size setting.
- Colour themes have not yet been formally checked against WCAG 2.1 AA contrast ratios.

## Reporting a barrier

Open an issue using the **Accessibility barrier** option in the *Bug report* template (or add the
`accessibility` label). Please describe your OS, the assistive technology you use, and what
you were trying to do. Accessibility barriers are treated as bugs, not feature requests.
