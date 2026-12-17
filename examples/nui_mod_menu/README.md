# FasterMP mod menu starter

Copy this folder as a FasterMP resource, refresh the resources on a test server,
and start the resource by its folder name. Join and type `/modmenu` (or
F9 `execute modmenu`, then close F9). Esc backs out one page and closes
the root menu. Classic/F9 and Ctrl+Shift+F8 remain available if focus is stuck.
No commands or privileges are added on the server side.

Edit `client.luau` to author a menu without changing HTML or JavaScript:

- `button`: runs `onSelect()`.
- `toggle`: starts with a boolean `value` and passes the new boolean to `onSelect(value)`.
- `choice`: use a list of `{id, label}` options and pass the selected ID to `onSelect(value)`.
- `submenu`: names another entry in `pages` with `page = "id"`.

An action may return `true, "Status text"` or `false, "Reason"`. Open,
close, or toggle the menu with the returned object's methods. Values live
in this resource for the current session unless your handler persists them.
Validate all server-side permissions and data on the server. This template
only composes UI and does not grant natives, admin powers, or command access.


Additional rows:
- slider: set min, max, step, value and onSelect(number). Left/right adjusts.
- text: set value, maxLength (1-160), optional placeholder and onSelect(string).
  Press A on the field to type with the controller. Done commits the field.
- section: a visual group heading with no action; set label.
- info: a read-only label with optional detail and a short string value.

Buttons and submenus accept an optional actionLabel. D-pad or left stick
moves; A activates; B backs out; X closes. Disabled and read-only rows are
skipped. Value checks run in the resource VM, including for browser callbacks.