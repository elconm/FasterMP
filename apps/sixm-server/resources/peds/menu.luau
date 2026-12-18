-- A menu is a Lua table. Browser inputs identify rows, not arbitrary actions.
if type(RegisterNUICallback) ~= "function" then return end
SixMModMenu = {}
local active = nil
local revision = 0
local function id(v)
    return type(v) == "string" and #v <= 48 and v:match("^[%w_-]+$") ~= nil
end
local function bounded(v, size)
    return type(v) == "string" and v ~= "" and #v <= size
end
local function page()
    return active.spec.pages[active.path[#active.path]]
end
local function send()
    revision += 1
    local p = page()
    local rows = {}
    for _, row in ipairs(p.items) do
        local options = {}
        if row.kind == "choice" then
            for _, option in ipairs(row.options) do
                table.insert(options, { id = option.id, label = option.label })
            end
        end
        table.insert(rows, { id = row.id, label = row.label, detail = row.detail,
            kind = row.kind, value = row.value, options = options, disabled = row.disabled == true,
            min = row.min, max = row.max, step = row.step, maxLength = row.maxLength, placeholder = row.placeholder,
            actionLabel = row.actionLabel, opens = row.opens == true })
    end
    local closeKey = active.spec.closeKey
    if type(closeKey) == "function" then closeKey = closeKey() end
    return SendNUIMessage({ action = "sixm-mod-menu:show", revision = revision, closeKey = closeKey,
        title = active.spec.title, page = p.title, screen = p.screen, cursor = p.cursor, large = p.large == true, description = p.description, depth = #active.path,
        rows = rows, canBack = #active.path > 1 or p.canBack == true, note = active.note })
end
local function close()
    if not active then return end
    local before = active
    active = nil
    revision += 1
    SendNUIMessage({ action = "sixm-mod-menu:hide", revision = revision })
    SetNuiFocus(false, false)
    if type(before.spec.onClose) == "function" then pcall(before.spec.onClose) end
end
local kinds = { button = true, toggle = true, choice = true, submenu = true,
    slider = true, text = true, section = true, info = true }
local function finite(n)
    return type(n) == "number" and n == n and math.abs(n) <= 1000000
end
local function slider_value(row, value)
    if not finite(value) or value < row.min or value > row.max then return nil end
    local ticks = (value - row.min) / row.step
    if math.abs(ticks - math.round(ticks)) > 0.000001 then return nil end
    return value
end
local function text_value(row, value)
    if type(value) ~= "string" or #value > row.maxLength * 4
        or value:find("%c") or (utf8.len(value) or math.huge) > row.maxLength then return nil end
    return value
end
function SixMModMenu.new(spec)
    assert(type(spec) == "table" and bounded(spec.title, 96) and type(spec.pages) == "table", "Menu needs title and pages")
    local root = spec.root or "main"
    assert(id(root) and spec.pages[root], "Menu root is missing")
    local total = 0
    for key, p in pairs(spec.pages) do
        total += 1
        assert(total <= 12 and id(key) and type(p) == "table" and bounded(p.title, 96)
            and (p.description == nil or bounded(p.description, 240))
            and type(p.items) == "table" and #p.items >= 1 and #p.items <= 24, "Invalid menu page")
        local seen = {}
        for _, row in ipairs(p.items) do
            assert(type(row) == "table" and id(row.id) and not seen[row.id] and bounded(row.label, 96)
                and kinds[row.kind] and (row.detail == nil or bounded(row.detail, 160))
                and (row.actionLabel == nil or bounded(row.actionLabel, 32)), "Invalid or duplicate menu row")
            seen[row.id] = true
            if row.kind == "submenu" then
                assert(id(row.page) and spec.pages[row.page], "Unknown submenu")
            else
                if row.kind ~= "section" and row.kind ~= "info" then
                    assert(type(row.onSelect) == "function", "Menu action needs onSelect")
                end
            end
            if row.kind == "toggle" then assert(type(row.value) == "boolean", "Toggle needs a boolean") end
            if row.kind == "slider" then
                assert(finite(row.min) and finite(row.max) and finite(row.step) and row.min < row.max
                    and row.step > 0 and (row.max - row.min) / row.step <= 10000
                    and slider_value(row, row.max) ~= nil and slider_value(row, row.value) ~= nil, "Invalid slider range or value")
            end
            if row.kind == "text" then
                assert(finite(row.maxLength) and row.maxLength % 1 == 0 and row.maxLength >= 1 and row.maxLength <= 160
                    and text_value(row, row.value) ~= nil
                    and (row.placeholder == nil or bounded(row.placeholder, 80)), "Invalid text field")
            end
            if row.kind == "info" then assert(row.value == nil or bounded(row.value, 96), "Invalid information value") end
            if row.kind == "choice" then
                assert(type(row.options) == "table" and #row.options >= 1 and #row.options <= 12, "Choice needs 1-12 options")
                local choices = {}
                for _, option in ipairs(row.options) do
                    assert(type(option) == "table" and id(option.id) and not choices[option.id] and bounded(option.label, 80), "Invalid choice")
                    choices[option.id] = true
                end
                assert(id(row.value) and choices[row.value], "Choice value is not listed")
            end
        end
    end
    local menu = {}
    function menu.open()
        if type(IsNuiReady) == "function" and not IsNuiReady() then return false end
        active = { spec = spec, path = {root}, owner = menu }
        SetNuiFocusKeepInput(false)
        local focused = SetNuiFocus(true, true)
        if not focused then active = nil; return false end
        local sent = send()
        if not sent then close(); return false end
        return true
    end
    function menu.refresh()
        if active and active.owner == menu then return send() end
        return false
    end
    function menu.close() if active and active.owner == menu then close() end end
    function menu.toggle() if active and active.owner == menu then close() else menu.open() end end
    return menu
end

RegisterNUICallback("mod-menu-action", function(data, reply)
    local function reject(message) reply({ ok = false, error = message }) end
    if not active or type(data) ~= "table" then
        return reject("This menu changed. Try again.")
    end
    -- Closing never waits for the page to catch up: the menu is redrawn just
    -- after it opens (the server's answer), and F3 pressed then was refused.
    if data.action == "close" then
        reply({ok = true}); close(); return
    end
    if data.revision ~= revision then
        return reject("This menu changed. Try again.")
    end
    if data.action == "back" and #active.path == 1 and type(active.spec.onBack) == "function" then
        local before = active
        local ok, handled = pcall(before.spec.onBack)
        if not ok then return reject("Could not navigate back.") end
        if handled then reply({ok = true}); if active == before then send() end; return end
    end
    if data.action == "close" or data.action == "back" and #active.path == 1 then
        reply({ok = true}); close(); return
    end
    if data.action == "back" then
        table.remove(active.path); active.note = nil; reply({ok = true}); send(); return
    end
    if data.action ~= "select" or not id(data.id) then return reject("Unknown menu action.") end
    local row
    for _, item in ipairs(page().items) do if item.id == data.id then row = item; break end end
    if not row or row.disabled or row.kind == "section" or row.kind == "info" then return reject("That option isn't available.") end
    if row.kind == "submenu" then
        for _, parent in ipairs(active.path) do if parent == row.page then return reject("Already in that menu.") end end
        table.insert(active.path, row.page); active.note = nil; reply({ok = true}); send(); return
    end
    local value
    if row.kind == "toggle" then
        if type(data.value) ~= "boolean" then return reject("Expected a toggle value.") end
        value = data.value
    elseif row.kind == "choice" then
        for _, option in ipairs(row.options) do if option.id == data.value then value = option.id; break end end
        if value == nil then return reject("Choose a listed option.") end
    elseif row.kind == "slider" then
        value = slider_value(row, data.value)
        if value == nil then return reject("Choose a value on the slider.") end
    elseif row.kind == "text" then
        value = text_value(row, data.value)
        if value == nil then return reject("Enter a valid single line of text.") end
    end
    local before = active
    local ok, accepted, note = pcall(row.onSelect, value)
    if not ok then return reject("The menu action failed.") end
    if accepted == false then return reject(bounded(note, 160) and note or "That action was declined.") end
    if row.kind ~= "button" then row.value = value end
    reply({ok = true})
    if active == before then active.note = bounded(note, 160) and note or nil; send() end
end)
