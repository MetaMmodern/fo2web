/* Synthetic DirectInput tests only: no game, browser, or real controller.
 * From recomp/:
 * clang -O1 -g -fsanitize=address,undefined -Iruntime \
 *   tests/fo2_dinput_pad_unit.c -o out/fo2_dinput_pad_unit
 * out/fo2_dinput_pad_unit
 * out/fo2_dinput_pad_unit hotplug
 * out/fo2_dinput_pad_unit off
 */
#define FLATOUT2 1
#include "../runtime/dinput_pad.c"
#include "../runtime/fo2_controller.c"
#include <assert.h>

uint8_t *g_mem;
uint8_t g_cbits[1u << 15];
static PadState physical;
static uint32_t scratch = 0x10000;
static int callbacks;
static uint8_t instance[0x244];
static unsigned ui_events;
static uint32_t ui_event[64][4], ui_manager[64];

void mem_commit(uint32_t addr, uint32_t size){
    assert(size && addr + size <= 0xa00000u);
    for (uint32_t p = addr >> 14; p <= (addr + size - 1u) >> 14; p++)
        g_cbits[p >> 3] |= (uint8_t)(1u << (p & 7));
}
uint32_t com_scratch(uint32_t n){
    uint32_t p = scratch;
    scratch += (n + 15u) & ~15u;
    mem_commit(p, n);
    return p;
}
uint32_t com_new_dieffect(void){ return com_scratch(16); }
uint32_t call_guest(CPU *c, uint32_t fn, int nargs, const uint32_t *args){
    if (fn == 0x00550350u){
        assert(nargs == 4 && ui_events < 64);
        ui_manager[ui_events] = c->eax;
        memcpy(ui_event[ui_events++], args, 16);
        /* Deliberate clobbers: the adapter must use a separate CPU snapshot. */
        c->eax = c->ecx = c->edx = 0xfeed;
        c->esp = 0; c->cf ^= 1;
        return 0;
    }
    assert(fn == 0x1234u && nargs == 2 && args[1] == 0x5678u);
    memcpy(instance, g_mem + args[0], sizeof instance);
    callbacks++;
    return 1; /* DIENUM_CONTINUE */
}
int gamepad_env_flag(const char *name, int dflt){
    const char *v = getenv(name);
    return !v || !*v ? dflt : strcmp(v, "0") && strcasecmp(v, "off");
}
void gamepad_init(void){}
int gamepad_read(PadState *s){ *s = physical; return s->connected; }
/* The platform rumble sink remains the source's weak no-op; below we check
 * the mixer's selected levels, not real motor delivery. */
void win32_post_message(uint32_t msg, uint32_t wp, uint32_t lp){
    (void)msg; (void)wp; (void)lp;
    assert(!"FlatOut must not manufacture NFS menu keystrokes");
}

/* Simulated original query functions: prove the wrappers preserve original
 * results and x86 return/stack behavior without executing any game code. */
static uint32_t original_result;
static void fake_return(CPU *c, unsigned args){
    c->eax = original_result;
    POP32(c->eip);
    c->esp += args * 4u;
}
void __real_sub_0055b490(CPU *c){ fake_return(c, 0); }
void __real_sub_00550190(CPU *c){
    /* One manager tick may poll the collection repeatedly; none of those
     * internal polls is a second menu input frame. */
    PUSH32(0x55e6b2);
    __wrap_sub_0055b490(c);
    PUSH32(0x5501bd);
    __wrap_sub_0055b490(c);
    fake_return(c, 1);
}
void __real_sub_00550270(CPU *c){ fake_return(c, 1); }
void __real_sub_005502b0(CPU *c){ fake_return(c, 1); }
void __real_sub_00550300(CPU *c){ fake_return(c, 1); }
void __real_sub_005503f0(CPU *c){ fake_return(c, 0); }
void __real_sub_00553220(CPU *c){ fake_return(c, 0); }
void __real_sub_0045dce0(CPU *c){ fake_return(c, 1); }
void __real_sub_0045f9f0(CPU *c){ fake_return(c, 0); }

static uint32_t method(CPU *c, uint32_t dev, const char *name,
                       uint32_t x, uint32_t y, uint32_t z){
    uint32_t a[8] = {dev, x, y, z};
    return dipad_call(c, dev, name, 4, a);
}
static void expect_nfs_untouched(void){
    for (uint32_t p = 0x800000; p < 0xa00000; p++) assert(g_mem[p] == 0xa5);
}

int main(int argc, char **argv){
    const char *mode = argc > 1 ? argv[1] : "on";
    setenv("NFSU2_PAD", mode, 1);
    setenv("FO2_PAD_TRACE", "1", 1);
    setenv("NFSU2_FF", "1", 1);
    g_mem = calloc(1, 0xa00000);
    assert(g_mem);
    mem_commit(0, 0xa00000);
    memset(g_mem + 0x800000, 0xa5, 0x200000);
    CPU cpu = {0};

    /* FlatOut's one startup enumeration must see the virtual pad even before
     * Chrome exposes a physical controller. No NFS rescan-global writes. */
    assert(dipad_enum(&cpu, 4, 0x1234, 0x5678, 1) == 0);
    expect_nfs_untouched();
    if (!strcmp(mode, "off")){
        assert(callbacks == 0);
        free(g_mem);
        puts("PASS: controller-off does not enumerate a device");
        return 0;
    }
    assert(callbacks == 1);
    assert((instance[0x24] & 0xff) == DI8DEVTYPE_GAMEPAD);
    memcpy(g_mem + 0x2000, instance + 4, 16);
    assert(dipad_guid(0x2000) == 1);
    assert(dipad_ff_on()); /* effect enumeration cannot wait for a physical pad */
    const uint32_t dev = 0x3000, state = 0x4000, prop = 0x5000;
    dipad_created(dev, 0x2000);
    assert(method(&cpu, dev, "GetDeviceState", 0x110, state, 0) == DI_OK);
    assert(MR32(state) == 32768 && MR32(state + 8) == 65535);
    assert(MR32(state + 0x20) == 0xffffffffu);
    assert(MR8(state + 0x30) == 0);

    /* FlatOut's EnumObjects callback sets every axis to -10000..10000. */
    MR32(prop) = 24; MR32(prop + 4) = 16;
    MR32(prop + 8) = 0; MR32(prop + 12) = 0; /* DIPH_DEVICE */
    MR32(prop + 16) = (uint32_t)-10000; MR32(prop + 20) = 10000;
    assert(method(&cpu, dev, "SetProperty", 4, prop, 0) == DI_OK);

    /* A late physical connection reaches the same DirectInput device with
     * proportional sticks/triggers, buttons and POV, not keyboard events. */
    physical.connected = 1;
    physical.family = PADF_XBOX;
    strcpy(physical.name, "Xbox Wireless Controller");
    physical.buttons = (1u << PAD_A) | (1u << PAD_START) | (1u << PAD_DUP);
    physical.axis[PAD_AXIS_LX] = 0.5f;
    physical.axis[PAD_AXIS_LT] = 0.25f;
    physical.axis[PAD_AXIS_RT] = 0.75f;
    assert(method(&cpu, dev, "GetDeviceState", 0x110, state, 0) == DI_OK);
    assert((int32_t)MR32(state) == 5000);
    assert((int32_t)MR32(state + 8) == 5000);
    assert((int32_t)MR32(state + 0x14) == -5000);
    assert(MR8(state + 0x30) == 0x80 && MR8(state + 0x37) == 0x80);
    assert(MR32(state + 0x20) == 0);
    expect_nfs_untouched();

    /* The exact application action map FlatOut passes to BuildActionMap.
     * Resolve each result through the same BYID GetObjectInfo API used by
     * its native defaults generator, including independent trigger axes. */
    static const uint32_t semantics[13] = {
        0x01008a01, 0x01014a04, 0x01039202, 0x01041203,
        0x01004c04, 0x01004408, 0x01001c03, 0x01000c01,
        0x01000c02, 0xff004400, 0xff004401, 0x010044fc, 0xff004402,
    };
    const uint32_t fmt = 0xb000, actions = 0xc000, info = 0xd000;
    MR32(fmt) = 0x148; MR32(fmt + 4) = 40; MR32(fmt + 12) = 13;
    MR32(fmt + 16) = actions;
    for (unsigned i = 0; i < 13; i++){
        MR32(actions + i * 40) = i;
        MR32(actions + i * 40 + 4) = semantics[i];
    }
    assert(method(&cpu, dev, "BuildActionMap", fmt, 0, 4) == DI_OK);
    assert(MR32(actions + 40 + 36) == 0); /* combined pedal unmapped */
    for (unsigned i = 0; i < 13; i++) if (i != 1){
        uint32_t a = actions + i * 40;
        assert(dipad_guid(a + 16) == 1 && MR32(a + 36) == 0x20);
        MR32(info) = 0x13c;
        assert(method(&cpu, dev, "GetObjectInfo", info, MR32(a + 32), 2) == DI_OK);
        if (i == 0) assert(MR32(info + 20) == 0);       /* LX */
        if (i == 2) assert(MR32(info + 20) == 0x14);    /* RT */
        if (i == 3) assert(MR32(info + 20) == 8);       /* LT */
    }
    /* Unknown semantic: no partial updates and no invented success. */
    uint8_t before_actions[13 * 40];
    MR32(actions + 12 * 40 + 4) = 0xdeadbeef;
    memcpy(before_actions, g_mem + actions, sizeof before_actions);
    assert(method(&cpu, dev, "BuildActionMap", fmt, 0, 4) == DIERR_UNSUPPORTED);
    assert(!memcmp(before_actions, g_mem + actions, sizeof before_actions));
    assert(method(&cpu, dev, "BuildActionMap", 0xfffffff0u, 0, 4) == DIERR_INVALIDPARAM);

    /* Existing failed bridge profiles are keyboard clones. Repair exactly
     * those, but leave keyboard/custom/foreign-device profiles untouched. */
    const uint32_t ctrl = 0x7000, table = 0x69b808;
    static const uint32_t keys[20] = {
        0x20, 0x12, 0x2e, 0x43, 0x42, 0x52, 0x23, 0x4c, 0x0d, 0x1b,
        0x26, 0x28, 0x25, 0x27, 0, 0, 0, 0, 0x5a, 0x41,
    };
    for (unsigned i = 0; i < 20; i++){
        MR32(table + i * 16) = i;
        MR32(table + i * 16 + 4) = keys[i];
    }
    MR32(ctrl) = 0x67b920;
    /* Native controller+8 holds PRODUCT, not INSTANCE, GUID. This was
     * the real missed case: instance-GUID-only tests hid the broken repair. */
    static const uint8_t pidvid[8] = {0, 0, 'P', 'I', 'D', 'V', 'I', 'D'};
    put_guid(ctrl + 8, family_vidpid(PADF_GENERIC, 0), 0, 0, pidvid);
    MR32(ctrl + 0x7a0) = 0x100000;
    MR32(ctrl + 0x7a4) = 0;
    MR32(0x100000 + 0x4674) = dev;
    assert(!dipad_guid(ctrl + 8) && fo2_virtual_controller(ctrl));
    memcpy(g_mem + ctrl + 0x644, g_mem + table, 320);
    assert(fo2_pad_keyboard_fallback(ctrl));
    MR32(ctrl + 0x658) = 0x11;
    MR32(ctrl + 0x688) = 0x22;
    assert(fo2_pad_keyboard_fallback(ctrl)); /* original keyboard-default version */
    memcpy(g_mem + ctrl + 0x644, g_mem + table, 320);
    original_result = 1;
    cpu.esp = 0x9000; MR32(cpu.esp) = 0xabcdef; cpu.ebx = ctrl;
    __wrap_sub_00553220(&cpu);
    assert(cpu.eax == 0 && cpu.eip == 0xabcdef && cpu.esp == 0x9004);
    MR32(ctrl + 0x648) = 0x58; /* even one custom key must survive */
    assert(!fo2_pad_keyboard_fallback(ctrl));
    cpu.esp = 0x9000;
    __wrap_sub_00553220(&cpu);
    assert(cpu.eax == 1);
    memcpy(g_mem + ctrl + 0x644, g_mem + table, 320);
    MR32(ctrl) = 0x67b818; /* actual keyboard */
    assert(!fo2_pad_keyboard_fallback(ctrl));
    MR32(ctrl) = 0x67b920;
    MR32(0x100000 + 0x4674) = 0xdeadbeef;
    assert(!fo2_pad_keyboard_fallback(ctrl));
    MR32(0x100000 + 0x4674) = dev;

    /* Menus and intro consume native query results, never keyboard arrays.
     * Poll directly through the lower device-poll hook used by movies:
     * no call to the normal sub_00550190 manager loop is required. */
    memset(&menu, 0, sizeof menu);
    FO2PadMenu dirs = {0};
    physical.axis[PAD_AXIS_LY] = -0.7f;
    physical.buttons = (1u << PAD_A) | (1u << PAD_DLEFT);
    fo2_menu_sample(&dirs, &physical);
    assert(dirs.pressed == ((1u << 8) | (1u << 10) | (1u << 12)));
    fo2_menu_sample(&dirs, &physical);
    assert(dirs.pressed == 0 && dirs.held != 0);
    physical.axis[PAD_AXIS_LY] = -0.45f;
    fo2_menu_sample(&dirs, &physical);
    assert(dirs.held & (1u << 10)); /* hysteresis */
    physical.axis[PAD_AXIS_LY] = -0.3f;
    fo2_menu_sample(&dirs, &physical);
    assert(!(dirs.held & (1u << 10)));
    original_result = 0;
    MR32(0xe000 + 4) = 2;
    MR32(0xe000 + 0x20) = ctrl;
    MR32(0x8e844c) = 0xe000; /* FlatOut manager, restored before the NFS guard */
    cpu.esp = 0x9000; MR32(cpu.esp) = 0x4c8695;
    __wrap_sub_0055b490(&cpu);
    assert(menu.pressed & (1u << 8));
    MR32(0x9000) = 0xabcdef;
    /* Regression: snapshot/housekeeping polls between movie and menu must
     * neither erase a press nor consume a later release. */
    cpu.esp = 0x9000; MR32(cpu.esp) = 0x55e6b2;
    __wrap_sub_0055b490(&cpu);
    assert(menu.pressed & (1u << 8));
    MR32(0x9000) = 0xabcdef;
    cpu.esp = 0x9000; MR32(cpu.esp + 4) = 8; cpu.ebx = 0xe000;
    __wrap_sub_00550270(&cpu); /* movie skip uses this ungated action query */
    assert(cpu.eax == 1);
    cpu.esp = 0x9000; MR32(cpu.esp + 4) = 8; cpu.ebx = 0xe000;
    __wrap_sub_005502b0(&cpu);
    assert(cpu.eax == 1 && cpu.eip == 0xabcdef && cpu.esp == 0x9008);
    assert(MR32(0xe000 + 0x10) == 1); /* manager records the actual source */
    assert(MR32(0xe000 + 0x18) == 0); /* does not force preferred/player device */
    /* Scripted title/profile menus use raw-key predicates, NOT the movie
     * action queries. Keep the key array unchanged and preserve raw results. */
    uint8_t keys_before[256];
    memcpy(keys_before, g_mem + 0x8d7d60, sizeof keys_before);
    for (unsigned action = 8; action <= 13; action++){
        menu.pressed = 1u << action;
        uint32_t vk = fo2_menu_event_vk(action);
        for (unsigned queued = 0; queued <= 1; queued++){
            MR32(0xe000 + 0x2c) = queued;
            cpu.esp = 0x9000; cpu.eax = vk;
            __wrap_sub_005503f0(&cpu);
            assert(cpu.eax == 1 && cpu.eip == 0xabcdef && cpu.esp == 0x9004);
        }
        cpu.esp = 0x9000; cpu.eax = 0x2e; /* never synthesize profile Delete */
        __wrap_sub_005503f0(&cpu);
        assert(cpu.eax == 0);
    }
    menu.pressed = 1u << 8;
    MR32(0xe000 + 0x2c) = 0;
    original_result = 0x80;
    cpu.esp = 0x9000; cpu.eax = 0x0d;
    __wrap_sub_005503f0(&cpu);
    assert(cpu.eax == 0x81);
    menu.pressed = 0;
    cpu.esp = 0x9000; cpu.eax = 0x0d;
    __wrap_sub_005503f0(&cpu);
    assert(cpu.eax == 0x80);
    original_result = 0;
    cpu.esp = 0x9000; cpu.eax = 0x0d;
    __wrap_sub_005503f0(&cpu);
    assert(cpu.eax == 0); /* held A must not confirm again */
    assert(!memcmp(keys_before, g_mem + 0x8d7d60, sizeof keys_before));
    menu.pressed = 1u << 8;
    /* Second query in the same frame sees the same edge. */
    cpu.esp = 0x9000;
    __wrap_sub_005502b0(&cpu);
    assert(cpu.eax == 1);
    MR32(0xe000 + 0x2c) = 1; /* native QUEUED UI mode, not a text-only gate */
    cpu.esp = 0x9000;
    __wrap_sub_005502b0(&cpu);
    assert(cpu.eax == 0);
    MR32(0xe000 + 0x2c) = 0;
    original_result = 0x80; /* never discard the original keyboard result */
    cpu.esp = 0x9000;
    __wrap_sub_005502b0(&cpu);
    assert(cpu.eax == 0x81);
    original_result = 0;
    cpu.esp = 0x9000; MR32(cpu.esp + 4) = 0xe000;
    __wrap_sub_00550190(&cpu);
    assert(menu.pressed == 0 && menu.held != 0);
    cpu.esp = 0x9000; MR32(cpu.esp + 4) = 8;
    __wrap_sub_00550300(&cpu);
    assert(cpu.eax == 0x80);

    /* Regression: profile creation switches from polling to queued UI.
     * No duplicate confirm while A is held across that transition. A fresh
     * press must enter the native event queue even though polled actions
     * correctly return 0 in this mode. */
    MR32(0xe000 + 0x2c) = 1;
    cpu.esp = 0x9000; MR32(cpu.esp + 4) = 0xe000;
    __wrap_sub_00550190(&cpu);
    assert(ui_events == 0);
    physical.buttons = 0;
    cpu.esp = 0x9000; MR32(cpu.esp + 4) = 0xe000;
    __wrap_sub_00550190(&cpu);
    physical.buttons = 1u << PAD_A;
    cpu.esp = 0x9000; cpu.ecx = 0x123; cpu.edx = 0x456; cpu.cf = 1;
    MR32(cpu.esp + 4) = 0xe000;
    __wrap_sub_00550190(&cpu);
    assert(ui_events == 1 && ui_manager[0] == 0xe000);
    assert(ui_event[0][0] == 0 && ui_event[0][1] == 0x0d &&
           ui_event[0][2] == 0 && ui_event[0][3] == 0);
    assert(cpu.eax == 0 && cpu.ecx == 0x123 && cpu.edx == 0x456 &&
           cpu.cf == 1 && cpu.esp == 0x9008 && cpu.eip == 0xabcdef);
    cpu.esp = 0x9000; MR32(cpu.esp) = 0x55e6b2;
    __wrap_sub_0055b490(&cpu);
    assert(ui_events == 1 && (menu.pressed & (1u << 8)));
    MR32(0x9000) = 0xabcdef;
    cpu.esp = 0x9000; MR32(cpu.esp + 4) = 8;
    __wrap_sub_005502b0(&cpu);
    assert(cpu.eax == 0); /* delivered by queue, not both paths */
    physical.buttons = 1u << PAD_B;
    cpu.esp = 0x9000; MR32(cpu.esp + 4) = 0xe000;
    __wrap_sub_00550190(&cpu);
    assert(ui_events == 2 && ui_event[1][0] == 0 && ui_event[1][1] == 0x1b);
    physical.buttons = 1u << PAD_DDOWN;
    cpu.esp = 0x9000; MR32(cpu.esp + 4) = 0xe000;
    __wrap_sub_00550190(&cpu);
    assert(ui_events == 3 && ui_event[2][0] == 0 && ui_event[2][1] == 0x28);

    /* Deterministic repeat tests: arrows only, native repeat switch honored,
     * at most one repeat after a stall, no repeats of A/B/Menu. */
    FO2MenuEvents repeats = {0};
    FO2PadMenu held = {.held = (1u << 8) | (1u << 11),
                      .pressed = (1u << 8) | (1u << 11)};
    assert(fo2_menu_events(&repeats, &held, 1, 1, 1.0) == held.pressed);
    held.pressed = 0;
    assert(fo2_menu_events(&repeats, &held, 1, 1, 1.34) == 0);
    assert(fo2_menu_events(&repeats, &held, 1, 0, 1.36) == 0);
    assert(fo2_menu_events(&repeats, &held, 1, 1, 1.36) == (1u << 11));
    assert(fo2_menu_events(&repeats, &held, 1, 1, 10.0) == (1u << 11));
    assert(fo2_menu_events(&repeats, &held, 1, 1, 10.0) == 0);
    assert(fo2_menu_events(&repeats, &held, 0, 1, 10.1) == 0);
    held.held = 1u << 8;
    assert(fo2_menu_events(&repeats, &held, 1, 1, 20.0) == 0);
    assert(fo2_menu_events(&repeats, &held, 1, 1, 100.0) == 0);
    /* Racing-device diagnostics must never select a pad, alter bindings,
     * or clobber the guest CPU beyond the original routine's effects. */
    uint32_t old_settings = MR32(0x69c2d0);
    const uint32_t fake_player = 0x180000, fake_settings = 0x181000;
    MR32(0x69c2d0) = fake_settings;
    MR32(fake_settings + 0x34) = 0; /* intentionally keep saved keyboard */
    MR32(fake_player + 0x32c) = ctrl;
    uint8_t bindings_before[320];
    memcpy(bindings_before, g_mem + ctrl + 0x644, sizeof bindings_before);
    uint32_t last_before = MR32(0xe010), preferred_before = MR32(0xe018);
    original_result = fake_player;
    cpu.esp = 0x9000; MR32(cpu.esp) = 0xabcdef;
    CPU expected = cpu;
    fake_return(&expected, 1);
    __wrap_sub_0045dce0(&cpu);
    assert(!memcmp(&cpu, &expected, sizeof cpu));
    cpu.esp = 0x9000; cpu.eax = UINT32_MAX; cpu.edx = 0x182000;
    MR32(cpu.edx + 0x464) = 0;
    expected = cpu;
    fake_return(&expected, 0);
    __wrap_sub_0045f9f0(&cpu);
    assert(!memcmp(&cpu, &expected, sizeof cpu));
    assert(MR32(fake_player + 0x32c) == ctrl && MR32(fake_settings + 0x34) == 0);
    assert(MR32(0xe010) == last_before && MR32(0xe018) == preferred_before);
    assert(!memcmp(bindings_before, g_mem + ctrl + 0x644, sizeof bindings_before));
    assert(trace_word(UINT32_MAX) == UINT32_MAX &&
           trace_field(UINT32_MAX, 4) == UINT32_MAX);
    MR32(0x69c2d0) = old_settings;
    original_result = 0;
    MR32(0x8e844c) = 0xa5a5a5a5;
    strcpy(physical.name, "Touch analog");
    fo2_menu_sample(&dirs, &physical);
    assert(dirs.held == 0); /* touch already has its own menu input */
    physical.name[0] = 0;

    /* Disconnect/reconnect, including the hotplug setting, must not lose
     * FlatOut's only device: the game has no NFS rescan path. */
    memset(&physical, 0, sizeof physical);
    for (int i = 0; i < 4; i++){
        assert(method(&cpu, dev, "GetDeviceState", 0x110, state, 0) == DI_OK);
        assert(MR8(state + 0x30) == 0 && (int32_t)MR32(state) == 0);
    }
    physical.connected = 1;
    physical.buttons = 1u << PAD_B;
    assert(method(&cpu, dev, "GetDeviceState", 0x110, state, 0) == DI_OK);
    assert(MR8(state + 0x31) == 0x80);

    /* Native DirectInput periodic effects create/start/stop without any
     * SPEED2.EXE car-jolt reads. The mixer sees the effect's real magnitude. */
    const uint32_t guid = 0x6000, effect_out = 0x6100, desc = 0x6200, periodic = 0x6300;
    put_ff_guid(guid, EF_SINE);
    MR32(desc) = 0x38;
    MR32(desc + 8) = FF_INFINITE;
    MR32(desc + 0x10) = 10000;
    MR32(desc + 0x2c) = 16;
    MR32(desc + 0x30) = periodic;
    MR32(periodic) = 7500;
    MR32(periodic + 12) = 80000;
    assert(method(&cpu, dev, "CreateEffect", guid, desc, effect_out) == DI_OK);
    uint32_t effect = MR32(effect_out);
    Eff *e = eff_of(effect);
    assert(e && e->kind == EF_SINE && e->mag == 7500 && e->period_us == 80000);
    uint32_t a[8] = {effect, 1, 0};
    assert(dipad_effect_call(&cpu, effect, "Start", 3, a) == DI_OK);
    ff_mix();
    assert(e->playing && fabsf(g_ff_last[0] - 0.75f) < 0.001f);
    assert(g_jolt == 0.f);
    assert(dipad_effect_call(&cpu, effect, "Stop", 1, a) == DI_OK);
    assert(!e->playing);
    ff_mix();
    setenv("NFSU2_FF", "0", 1);
    assert(!dipad_ff_on());
    expect_nfs_untouched();
    free(g_mem);
    puts("PASS: device/state, action map, migration, movie polling, queued UI transition/repeats, reconnect, effects");
    return 0;
}
