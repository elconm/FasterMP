import Code from "../../Code";
import { ApiGroup, Jump } from "../../Api";
import { input } from "../reference";

export const metadata = { title: "Input" };

const actions =
  "menu console ride spawn chat command_chat roster talk up down left right accept back secondary tertiary page_up page_down hotmic".split(
    " ",
  );
const pads =
  "a b x y up down left right lb rb lb+left lb+right rb+up rb+down".split(" ");
const keys = [
  "a–z",
  "0–9",
  "f1–f12",
  "enter / return",
  "escape / esc",
  "tab",
  "space",
  "backspace",
  "up down left right",
  "pageup pagedown",
  "home end",
  "insert delete",
  "shift ctrl",
  "lalt / alt",
  "rshift rcontrol",
  "capital / capslock",
  "minus equals",
  "lbracket rbracket backslash",
  "semicolon apostrophe",
  "comma period",
  "slash or /",
  "grave / backquote or `",
  "numpad0–numpad9",
  "numpadmultiply numpadadd",
  "numpadsubtract numpaddecimal numpaddivide",
];

function Chips({ list }) {
  return (
    <div className="chips">
      {list.map((k) => (
        <code key={k}>{k}</code>
      ))}
    </div>
  );
}

export default function Input() {
  const groups = [
    ...input,
    { id: "names", title: "Names" },
    { id: "text-box", title: "A text box" },
  ];
  return (
    <>
      <div className="eyebrow">Scripting reference</div>
      <h1>Input</h1>
      <p className="lead">
        Read keys, rebindable actions and controller buttons in client scripts,
        usually from a <code>tick</code> handler. Claim input while your
        interface is open so the character doesn’t move underneath it.
      </p>
      <Jump groups={groups} />
      {input.map((group) => (
        <ApiGroup group={group} key={group.id} />
      ))}

      <h2 id="names">Names</h2>
      <h3>Actions</h3>
      <p>
        Each player can rebind these with /rebinds. Use them for anything a
        player might want to move.
      </p>
      <Chips list={actions} />
      <h3>Controller buttons and chords</h3>
      <Chips list={pads} />
      <h3>Keys</h3>
      <p>Key names are not case-sensitive.</p>
      <Chips list={keys} />

      <h2 id="text-box">A text box</h2>
      <p>
        This reads a short line of text into a panel, then hands control back.
        It shows how claims, typed text and panels fit together.
      </p>
      <Code>{`local open, text = false, ""

local function draw()
    ui.show("left", 32, {
        { band = "title", spans = {{0, "Name your crew"}} },
        { spans = {{0, text .. "_", "value"}} },
        { band = "rule" },
        { spans = {{0, "Enter to save, Esc to cancel", "dim"}} },
    })
end

local function close()
    open = false
    input.text(false)
    input.capture(false)
    ui.hide("left")
end

register_command("crew", function()
    open, text = true, ""
    input.capture(true)
    input.text(true)
    draw()
end)

on("tick", function()
    if not open then return end
    local typed = input.typed()
    if typed == "" then return end
    for _, c in utf8.codes(typed) do
        if c == 13 then -- Enter
            net.emit("crew:name", text)
            close()
            return
        elseif c == 27 then -- Escape
            close()
            return
        elseif c == 8 then -- Backspace
            if #text > 0 then
                text = string.sub(text, 1, utf8.offset(text, -1) - 1)
            end
        elseif c >= 32 and #text < 24 then
            text ..= utf8.char(c)
        end
    end
    draw()
end)

on("resource_stopping", close)`}</Code>
      <p>
        The server still has to check the name it receives: its length, its
        characters and whether the sender may set it.
      </p>
    </>
  );
}
