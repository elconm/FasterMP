// SDK boundary only. The reader and motor own separate objects on separate workers.
#define WIN32_LEAN_AND_MEAN
#ifndef WINVER
#define WINVER 0x0602
#endif
#define DIRECTINPUT_VERSION 0x0800
#define COBJMACROS
#include <windows.h>
#include <objbase.h>
#include <cfgmgr32.h>
#include <dinput.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    GUID id;
    DWORD product;
    WCHAR name[128];
} Entry;

typedef struct {
    DWORD axes, hats, buttons;
    DWORD codes[352];
    LONG low[64], high[64];
} Layout;

typedef struct {
    LONG axes[64];
    DWORD hats[32];
    BYTE buttons[256];
} Reading;

C_ASSERT(sizeof(Entry) == 276);
C_ASSERT(sizeof(Layout) == 1932);
C_ASSERT(sizeof(Reading) == 640);

typedef struct {
    HCMNOTIFICATION notification;
    volatile LONG changed;
    HMODULE module;
    IDirectInput8W *api;
} Context;

typedef HRESULT (WINAPI *CreateInput)(HINSTANCE,DWORD,REFIID,LPVOID*,LPUNKNOWN);

Context *sixm_di_start(void) {
    HMODULE owner = NULL;
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
            GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            (LPCWSTR)&sixm_di_start, &owner)) return NULL;
    Context *ctx = calloc(1, sizeof(*ctx));
    if (!ctx) return NULL;
    if (FAILED(CoInitializeEx(NULL, COINIT_MULTITHREADED))) {
        free(ctx);
        return NULL;
    }
    ctx->module = LoadLibraryExW(L"dinput8.dll", NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (ctx->module) {
        CreateInput create = (CreateInput)GetProcAddress(ctx->module, "DirectInput8Create");
        if (create && SUCCEEDED(create(owner, DIRECTINPUT_VERSION,
                &IID_IDirectInput8W, (void**)&ctx->api, NULL))) return ctx;
        FreeLibrary(ctx->module);
    }
    CoUninitialize();
    free(ctx);
    return NULL;
}

// Notification payloads, including paths, never enter application state.
static DWORD CALLBACK changed(HCMNOTIFICATION registration, void *context,
        CM_NOTIFY_ACTION action, PCM_NOTIFY_EVENT_DATA event, DWORD bytes) {
    (void)registration; (void)action; (void)event; (void)bytes;
    InterlockedExchange(&((Context*)context)->changed, 1);
    return ERROR_SUCCESS;
}

int sixm_di_notice(Context *ctx) {
    if (!ctx->notification) {
        // GUID_DEVINTERFACE_HID (Windows SDK hidclass.h).
        static const GUID hid = {0x4d1e55b2,0xf16f,0x11cf,{0x88,0xcb,0,0x11,0x11,0,0,0x30}};
        CM_NOTIFY_FILTER filter = {0};
        filter.cbSize = sizeof(filter);
        filter.FilterType = CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE;
        filter.u.DeviceInterface.ClassGuid = hid;
        HCMNOTIFICATION handle = NULL;
        if (CM_Register_Notification(&filter,ctx,changed,&handle) != CR_SUCCESS) return -1;
        ctx->notification = handle;
        return 1;
    }
    return InterlockedExchange(&ctx->changed, 0);
}

void sixm_di_finish(Context *ctx) {
    // Never detach a live DLL callback. Only the scanner owns a registration.
    if (ctx->notification) {
        while (CM_Unregister_Notification(ctx->notification) != CR_SUCCESS) Sleep(100);
    }
    IDirectInput8_Release(ctx->api);
    FreeLibrary(ctx->module);
    CoUninitialize();
    free(ctx);
}

typedef struct {
    Entry *items;
    DWORD count, capacity;
} Scan;

static BOOL CALLBACK collect(const DIDEVICEINSTANCEW *info, void *user) {
    if (GET_DIDEVICE_TYPE(info->dwDevType) == DI8DEVTYPE_KEYBOARD ||
        GET_DIDEVICE_TYPE(info->dwDevType) == DI8DEVTYPE_MOUSE) return DIENUM_CONTINUE;
    Scan *scan = user;
    if (scan->count >= scan->capacity) {
        ++scan->count; // signal incomplete identity set; retry with more room
        return DIENUM_STOP;
    }
    Entry *item = &scan->items[scan->count++];
    item->id = info->guidInstance;
    // Only the PIDVID product GUID convention contains product codes.
    item->product = memcmp(info->guidProduct.Data4 + 2, "PIDVID", 6) == 0
        ? info->guidProduct.Data1 : 0;
    memcpy(item->name, info->tszProductName, sizeof(item->name));
    item->name[127] = 0;
    return DIENUM_CONTINUE;
}

int sixm_di_scan(Context *ctx, Entry *out, DWORD capacity) {
    Scan s = {out, 0, capacity};
    HRESULT hr = IDirectInput8_EnumDevices(ctx->api, DI8DEVCLASS_GAMECTRL,
                                          collect, &s, DIEDFL_ATTACHEDONLY);
    return FAILED(hr) ? -1 : (int)s.count;
}

typedef struct {
    DWORD codes[352];
    DWORD count;
} Objects;

static BOOL CALLBACK object(const DIDEVICEOBJECTINSTANCEW *o, void *user) {
    Objects *objects = user;
    DWORD kind = DIDFT_GETTYPE(o->dwType);
    if (kind != DIDFT_ABSAXIS && kind != DIDFT_POV && !(kind & DIDFT_BUTTON))
        return DIENUM_CONTINUE;
    if (objects->count >= 352) {
        ++objects->count;
        return DIENUM_STOP;
    }
    objects->codes[objects->count++] = o->dwType & 0x00FFFFFF;
    return DIENUM_CONTINUE;
}

static int order(const void *a, const void *b) {
    DWORD x = *(const DWORD*)a, y = *(const DWORD*)b;
    return (x > y) - (x < y);
}

static BOOL configure(IDirectInputDevice8W *dev, Layout *layout) {
    Objects objects = {0};
    if (FAILED(IDirectInputDevice8_EnumObjects(dev, object, &objects,
            DIDFT_ABSAXIS | DIDFT_BUTTON | DIDFT_POV)) ||
        !objects.count || objects.count > 352) return FALSE;

    // Build an explicit offset map from stable object types and instances,
    // never from driver enumeration order or guessed pedal positions.
    qsort(objects.codes, objects.count, sizeof(DWORD), order);
    DIOBJECTDATAFORMAT fields[352] = {0};
    for (DWORD i = 0; i < objects.count; ++i) {
        DWORD code = objects.codes[i], kind = DIDFT_GETTYPE(code);
        if (i && code == objects.codes[i - 1]) return FALSE;
        fields[i].dwType = layout->codes[i] = code;
        if (kind == DIDFT_ABSAXIS) {
            if (layout->axes >= 64) return FALSE;
            fields[i].dwOfs = (DWORD)offsetof(Reading, axes) + 4 * layout->axes++;
        } else if (kind == DIDFT_POV) {
            if (layout->hats >= 32) return FALSE;
            fields[i].dwOfs = (DWORD)offsetof(Reading, hats) + 4 * layout->hats++;
        } else {
            if (layout->buttons >= 256) return FALSE;
            fields[i].dwOfs = (DWORD)offsetof(Reading, buttons) + layout->buttons++;
        }
    }
    DIDATAFORMAT format = {sizeof(DIDATAFORMAT), sizeof(DIOBJECTDATAFORMAT),
                           DIDF_ABSAXIS, sizeof(Reading), objects.count, fields};
    if (FAILED(IDirectInputDevice8_SetDataFormat(dev, &format))) return FALSE;
    for (DWORD n = 0; n < layout->axes; ++n) {
        DIPROPRANGE limits = {0};
        limits.diph.dwSize = sizeof(limits);
        limits.diph.dwHeaderSize = sizeof(limits.diph);
        limits.diph.dwHow = DIPH_BYOFFSET;
        limits.diph.dwObj = n * 4;
        if (FAILED(IDirectInputDevice8_GetProperty(dev, DIPROP_RANGE, &limits.diph))
            || limits.lMin == DIPROPRANGE_NOMIN || limits.lMax == DIPROPRANGE_NOMAX
            || limits.lMin >= limits.lMax) continue; // zero pair: omit this axis
        layout->low[n] = limits.lMin;
        layout->high[n] = limits.lMax;
    }
    return TRUE;
}

static BOOL focused(HWND window) {
    DWORD owner = 0;
    return window && IsWindow(window) && GetAncestor(window, GA_ROOT) == window &&
        GetForegroundWindow() == window && GetWindowThreadProcessId(window, &owner) &&
        owner == GetCurrentProcessId();
}

IDirectInputDevice8W *sixm_di_open(Context *ctx, HWND window,
                                  const Entry *item, Layout *layout) {
    IDirectInputDevice8W *dev = NULL;
    if (!focused(window)) return NULL;
    if (FAILED(IDirectInput8_CreateDevice(ctx->api, &item->id, &dev, NULL))) return NULL;
    if (FAILED(IDirectInputDevice8_SetCooperativeLevel(dev, window,
            DISCL_FOREGROUND | DISCL_NONEXCLUSIVE)) ||
            !configure(dev, layout) || !focused(window) || FAILED(IDirectInputDevice8_Acquire(dev))) {
        IDirectInputDevice8_Release(dev);
        return NULL;
    }
    return dev;
}

// Only the driving reader, once per observed connection while logging.
typedef struct {
    HRESULT caps_hr, center_hr;
    DWORD flags, type, period, resolution, driver, firmware, center;
    HRESULT object_hr[64];
    DWORD actuator[64];
} Facts;
C_ASSERT(sizeof(Facts) == 548);

void sixm_di_facts(IDirectInputDevice8W *dev, DWORD axes, Facts *out) {
    DIDEVCAPS caps = {0};
    caps.dwSize = sizeof(caps);
    out->caps_hr = IDirectInputDevice8_GetCapabilities(dev, &caps);
    if (SUCCEEDED(out->caps_hr)) {
        out->flags = caps.dwFlags;
        out->type = caps.dwDevType;
        out->period = caps.dwFFSamplePeriod;
        out->resolution = caps.dwFFMinTimeResolution;
        out->driver = caps.dwFFDriverVersion;
        out->firmware = caps.dwFirmwareRevision;
    }
    DIPROPDWORD center = {0};
    center.diph.dwSize = sizeof(center);
    center.diph.dwHeaderSize = sizeof(center.diph);
    center.diph.dwHow = DIPH_DEVICE;
    out->center_hr = IDirectInputDevice8_GetProperty(dev, DIPROP_AUTOCENTER, &center.diph);
    if (SUCCEEDED(out->center_hr)) out->center = center.dwData;
    for (DWORD n = 0; n < axes && n < 64; ++n) {
        DIDEVICEOBJECTINSTANCEW object = {0};
        object.dwSize = sizeof(object);
        out->object_hr[n] = IDirectInputDevice8_GetObjectInfo(dev, &object, n * 4, DIPH_BYOFFSET);
        if (SUCCEEDED(out->object_hr[n]))
            out->actuator[n] = (object.dwFlags & DIDOI_FFACTUATOR) != 0;
    }
}

int sixm_di_read(IDirectInputDevice8W *dev, Reading *out) {
    if (FAILED(IDirectInputDevice8_Poll(dev))) return 0;
    return SUCCEEDED(IDirectInputDevice8_GetDeviceState(dev, sizeof(*out), out));
}

void sixm_di_close(IDirectInputDevice8W *dev) {
    IDirectInputDevice8_Unacquire(dev);
    IDirectInputDevice8_Release(dev);
}

// For the local test log only: how far opening came, the driver's last answer
// about the motor, and its last error.
static volatile LONG motor_step, motor_flags, motor_error;
void sixm_motor_note(DWORD *out) {
    out[0] = (DWORD)motor_step;
    out[1] = (DWORD)motor_flags;
    out[2] = (DWORD)motor_error;
}
static BOOL good(HRESULT hr) {
    if (hr != DI_OK) InterlockedExchange(&motor_error, hr);
    return hr == DI_OK;
}
static void step(LONG n) { InterlockedExchange(&motor_step, n); }

// Separate worker and device object. Never change the input cooperative level.
// Reject implicit springs, unknown centring, existing effects and ambiguous axes.
typedef struct {
    HANDLE only; // one FasterMP at a time, from before the spring to after it
    Context *ctx;
    IDirectInputDevice8W *device;
    IDirectInputEffect *effect;
    IDirectInputEffect *damper; // optional: not every wheel has one
    HWND window;
    BOOL acquired, restore;
    DWORD prior;
    DWORD axis;
} Motor;

static BOOL spring_read(IDirectInputDevice8W *dev, DWORD *value) {
    DIPROPDWORD spring = {{sizeof(DIPROPDWORD), sizeof(DIPROPHEADER), 0, DIPH_DEVICE}, 0xffffffff};
    if (IDirectInputDevice8_GetProperty(dev, DIPROP_AUTOCENTER, &spring.diph) != DI_OK ||
        (spring.dwData != DIPROPAUTOCENTER_OFF && spring.dwData != DIPROPAUTOCENTER_ON)) return FALSE;
    *value = spring.dwData;
    return TRUE;
}

static BOOL spring_set(IDirectInputDevice8W *dev, DWORD value) {
    DIPROPDWORD spring = {{sizeof(DIPROPDWORD), sizeof(DIPROPHEADER), 0, DIPH_DEVICE}, value};
    DWORD check = 0;
    HRESULT hr = IDirectInputDevice8_SetProperty(dev, DIPROP_AUTOCENTER, &spring.diph);
    return spring_read(dev, &check) && check == value && hr == DI_OK;
}

static BOOL no_spring(IDirectInputDevice8W *dev) {
    DWORD current = 0;
    return spring_read(dev, &current) && current == DIPROPAUTOCENTER_OFF;
}

int sixm_motor_cleanup_ok(HRESULT hr, int lost) {
    if (SUCCEEDED(hr)) return 1;
    return lost && (hr == DIERR_NOTEXCLUSIVEACQUIRED || hr == DIERR_INPUTLOST ||
        hr == DIERR_NOTACQUIRED);
}

static BOOL cleaned(Motor *m, HRESULT hr) {
    HWND foreground = GetForegroundWindow();
    BOOL lost = IsWindow(m->window) && foreground && IsWindow(foreground) && foreground != m->window;
    return sixm_motor_cleanup_ok(hr, lost);
}

// Attempt every release even after a failure. A missing foreground window
// alone does not prove that exclusive acquisition was lost normally.
int sixm_motor_close(Motor *m) {
    int fault = 0;
    if (m->damper) {
        if (!cleaned(m, IDirectInputEffect_Stop(m->damper))) fault = 3;
        if (!cleaned(m, IDirectInputEffect_Unload(m->damper))) fault = 3;
        IDirectInputEffect_Release(m->damper);
    }
    if (m->effect) {
        if (!cleaned(m, IDirectInputEffect_Stop(m->effect))) fault = 3;
        if (!cleaned(m, IDirectInputEffect_Unload(m->effect))) fault = 3;
        IDirectInputEffect_Release(m->effect);
    }
    if (m->acquired) {
        if (!cleaned(m, IDirectInputDevice8_SendForceFeedbackCommand(m->device,
                DISFFC_SETACTUATORSOFF))) fault = 3;
        if (!cleaned(m, IDirectInputDevice8_Unacquire(m->device))) fault = 3;
    }
    if (m->restore && !spring_set(m->device, m->prior)) fault = 2;
    if (m->device) IDirectInputDevice8_Release(m->device);
    if (m->ctx) sixm_di_finish(m->ctx);
    if (m->only) {
        ReleaseMutex(m->only);
        CloseHandle(m->only);
    }
    free(m);
    return fault;
}

int sixm_motor_allowed(DWORD state) {
    const DWORD required = DIGFFS_ACTUATORSON | DIGFFS_POWERON |
        DIGFFS_SAFETYSWITCHON | DIGFFS_USERFFSWITCHON;
    return (state & required) == required &&
        !(state & (DIGFFS_DEVICELOST | DIGFFS_PAUSED | DIGFFS_POWEROFF |
        DIGFFS_SAFETYSWITCHOFF | DIGFFS_USERFFSWITCHOFF | DIGFFS_ACTUATORSOFF));
}

static BOOL motor_state(Motor *m, DWORD required) {
    DWORD state = 0;
    BOOL read = good(IDirectInputDevice8_GetForceFeedbackState(m->device, &state));
    // Without "empty" and "stopped", which change with every push.
    InterlockedExchange(&motor_flags, (LONG)(state & ~3u));
    return read &&
        (state & required) == required && sixm_motor_allowed(state);
}

Motor *sixm_motor_open(HWND window, const BYTE *id, DWORD slot, const DWORD *signature, DWORD count, int *fault) {
    InterlockedExchange(&motor_error, 0);
    InterlockedExchange(&motor_flags, 0);
    step(1); // the window in front
    if (!focused(window) || slot >= 64) return NULL;
    Motor *m = calloc(1, sizeof(*m));
    if (!m) return NULL;
    GUID guid;
    memcpy(&guid, id, sizeof(guid));
    m->window = window;
    // The spring is a setting of our device object and goes in before Acquire,
    // as in Microsoft's force feedback sample. Two games at once must not mix
    // theirs up, so the whole of it belongs to one. Closed on this thread too.
    HANDLE only = CreateMutexW(NULL, FALSE, L"Local\\SixM.WheelForce");
    DWORD turn = only ? WaitForSingleObject(only, 0) : WAIT_FAILED;
    if (turn != WAIT_OBJECT_0 && turn != WAIT_ABANDONED) {
        if (only) CloseHandle(only);
        free(m);
        return NULL;
    }
    m->only = only;
    m->ctx = sixm_di_start();
    if (!m->ctx || !good(IDirectInput8_CreateDevice(m->ctx->api, &guid, &m->device, NULL))) goto fail;
    step(2); // a wheel with a motor, for us alone
    IDirectInputDevice8W *dev = m->device;
    DIDEVCAPS caps = {0};
    caps.dwSize = sizeof(caps);
    Layout layout = {0};
    if (!good(IDirectInputDevice8_GetCapabilities(dev, &caps)) ||
        !(caps.dwFlags & DIDC_FORCEFEEDBACK) ||
        GET_DIDEVICE_TYPE(caps.dwDevType) != DI8DEVTYPE_DRIVING ||
        !good(IDirectInputDevice8_SetCooperativeLevel(dev, window, DISCL_FOREGROUND | DISCL_EXCLUSIVE)) ||
        !configure(dev, &layout) || slot >= layout.axes) goto fail;
    DWORD n = layout.axes + layout.hats + layout.buttons;
    if (count != n + 2 * layout.axes || memcmp(signature, layout.codes, n * sizeof(DWORD))) goto fail;
    for (DWORD i = 0; i < layout.axes; ++i) {
        if ((DWORD)layout.low[i] != signature[n + 2*i] ||
            (DWORD)layout.high[i] != signature[n + 2*i + 1]) goto fail;
    }
    step(3); // the steering axis has the motor
    m->axis = slot * 4;
    DIDEVICEOBJECTINSTANCEW o = {0};
    o.dwSize = sizeof(o);
    if (IDirectInputDevice8_GetObjectInfo(dev, &o, m->axis, DIPH_BYOFFSET) != DI_OK ||
        !(o.dwFlags & DIDOI_FFACTUATOR) || !focused(window)) goto fail;
    *fault = 1;
    step(4); // the driver's own spring is off
    if (!spring_read(dev, &m->prior)) goto fail;
    // Do not write if already off. Even unsupported setters need verified OFF.
    if (m->prior != DIPROPAUTOCENTER_OFF) {
        m->restore = TRUE; // a failed write might still have taken effect
        if (!spring_set(dev, DIPROPAUTOCENTER_OFF)) goto fail;
    }
    if (!no_spring(dev)) goto fail;
    *fault = 3;
    step(5); // ours alone now
    if (!focused(window) || !good(IDirectInputDevice8_Acquire(dev))) goto fail;
    m->acquired = TRUE;
    if (!no_spring(dev)) { *fault = 1; goto fail; }
    step(6); // the driver says the motor may run
    if (!focused(window) || !motor_state(m, DIGFFS_EMPTY)) goto fail;
    step(7); // the effect

    LONG direction = DI_FFNOMINALMAX;
    DICONSTANTFORCE neutral = {0};
    DIEFFECT p = {0};
    p.dwSize = sizeof(p);
    p.dwFlags = DIEFF_CARTESIAN | DIEFF_OBJECTOFFSETS;
    p.dwDuration = 100000; // microseconds, never INFINITE
    p.dwGain = DI_FFNOMINALMAX;
    p.dwTriggerButton = DIEB_NOTRIGGER;
    p.cAxes = 1;
    p.rgdwAxes = &m->axis;
    p.rglDirection = &direction;
    p.cbTypeSpecificParams = sizeof(neutral);
    p.lpvTypeSpecificParams = &neutral;
    if (!good(IDirectInputDevice8_CreateEffect(dev, &GUID_ConstantForce, &p, &m->effect, NULL))) goto fail;
    // The wheel's own damper: like the push, it lasts 100 ms unless renewed
    // with fresh input. A wheel without one still gets the push.
    DICONDITION loose = {0};
    DIEFFECT d = p;
    d.cbTypeSpecificParams = sizeof(loose);
    d.lpvTypeSpecificParams = &loose;
    if (IDirectInputDevice8_CreateEffect(dev, &GUID_Damper, &d, &m->damper, NULL) != DI_OK) m->damper = NULL;
    step(8); // ready
    return m;
fail:
    if (sixm_motor_close(m) == 2) *fault = 2;
    return NULL;
}

int sixm_motor_ready(Motor *m) {
    if (!focused(m->window)) return -2;
    if (!no_spring(m->device)) return -1;
    BOOL safe = motor_state(m, 0);
    return focused(m->window) ? safe : -2;
}

// No driver queries between the Rust deadline check and this one-shot update.
// DIEP_START restarts this single effect with iteration count one.
int sixm_motor_once(Motor *m, LONG value, LONG damper) {
    if (!focused(m->window)) return -2;
    if (value < -DI_FFNOMINALMAX || value > DI_FFNOMINALMAX) return 0;
    if (damper < 0 || damper > DI_FFNOMINALMAX) return 0;
    if (m->damper) {
        // Best effort: the push goes on without it.
        DICONDITION c = {0, damper, damper, DI_FFNOMINALMAX, DI_FFNOMINALMAX, 0};
        DIEFFECT d = {0};
        d.dwSize = sizeof(d);
        d.dwFlags = DIEFF_CARTESIAN | DIEFF_OBJECTOFFSETS;
        d.cbTypeSpecificParams = sizeof(c);
        d.lpvTypeSpecificParams = &c;
        IDirectInputEffect_SetParameters(m->damper, &d, DIEP_TYPESPECIFICPARAMS | DIEP_START);
    }
    DICONSTANTFORCE force = {value};
    DIEFFECT p = {0};
    p.dwSize = sizeof(p);
    p.dwFlags = DIEFF_CARTESIAN | DIEFF_OBJECTOFFSETS;
    p.cbTypeSpecificParams = sizeof(force);
    p.lpvTypeSpecificParams = &force;
    return good(IDirectInputEffect_SetParameters(m->effect, &p,
            DIEP_TYPESPECIFICPARAMS | DIEP_START));
}

// Stops the push and the damper; true only when both stopped.
int sixm_motor_stop(Motor *m) {
    int ok = IDirectInputEffect_Stop(m->effect) == DI_OK;
    if (m->damper && IDirectInputEffect_Stop(m->damper) != DI_OK) ok = 0;
    return ok;
}
