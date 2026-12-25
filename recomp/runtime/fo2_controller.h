/* FlatOut-specific controller helpers, independently testable on synthetic
 * memory. Native menu action ids are from the table at 0x69b808; gameplay
 * stays on FlatOut's own DirectInput controller and saved action records. */
#ifndef FO2_CONTROLLER_H
#define FO2_CONTROLLER_H
#include "cpu.h"
#include "gamepad.h"

typedef struct { uint32_t held, pressed; int horizontal, vertical; } FO2PadMenu;

static int fo2_menu_axis(float v, int prev){
    if (!isfinite(v)) return 0;
    if (v < -0.55f || (prev < 0 && v < -0.4f)) return -1;
    if (v > 0.55f || (prev > 0 && v > 0.4f)) return 1;
    return 0;
}
static void fo2_menu_sample(FO2PadMenu *m, const PadState *s){
    uint32_t held = 0;
    if (s->connected && strcmp(s->name, "Touch analog")){
        m->horizontal = fo2_menu_axis(s->axis[PAD_AXIS_LX], m->horizontal);
        m->vertical = fo2_menu_axis(s->axis[PAD_AXIS_LY], m->vertical);
        uint32_t b = s->buttons;
        if (b & (1u << PAD_A)) held |= 1u << 8;          /* confirm */
        if (b & ((1u << PAD_B) | (1u << PAD_START))) held |= 1u << 9;
        if ((b & (1u << PAD_DUP)) || m->vertical < 0) held |= 1u << 10;
        if ((b & (1u << PAD_DDOWN)) || m->vertical > 0) held |= 1u << 11;
        if ((b & (1u << PAD_DLEFT)) || m->horizontal < 0) held |= 1u << 12;
        if ((b & (1u << PAD_DRIGHT)) || m->horizontal > 0) held |= 1u << 13;
    } else m->horizontal = m->vertical = 0;
    m->pressed = held & ~m->held;
    m->held = held;
}
static uint32_t fo2_menu_event_vk(unsigned action){
    static const uint32_t keys[6] = {0x0d, 0x1b, 0x26, 0x28, 0x25, 0x27};
    return action >= 8 && action <= 13 ? keys[action - 8] : 0;
}
static int fo2_menu_raw_action(uint32_t vk){
    for (unsigned action = 8; action <= 13; action++)
        if (fo2_menu_event_vk(action) == vk) return (int)action;
    return -1;
}

typedef struct { int active; uint32_t held; double next[4]; } FO2MenuEvents;
/* +0x2c means queued UI delivery, NOT text entry. Only navigation repeats;
 * a held confirm must not create/accept several profiles or dialogs. */
static uint32_t fo2_menu_events(FO2MenuEvents *q, const FO2PadMenu *m,
                                int queued, int repeat, double now){
    if (!queued){ memset(q, 0, sizeof *q); return 0; }
    uint32_t events = m->pressed;
    for (unsigned i = 0; i < 4; i++){
        uint32_t bit = 1u << (10u + i);
        if (!(m->held & bit)){ q->next[i] = 0; continue; }
        if ((m->pressed & bit) || !q->active || !(q->held & bit))
            q->next[i] = now + 0.35;
        else if (repeat && now >= q->next[i]){
            events |= bit;
            q->next[i] = now + 0.09;                    /* no catch-up bursts */
        }
    }
    q->active = 1;
    q->held = m->held;
    return events;
}

/* sub_0055d1b0 copies guidProduct to controller+8. It is NOT guidInstance,
 * so dipad_guid(controller+8) cannot identify these native objects.
 * Follow the native controller's input collection and slot instead. */
static int fo2_virtual_controller(uint32_t ctrl){
    if (!ctrl || ctrl > UINT32_MAX - 0x7a8u ||
        !mem_is_committed(ctrl) || !mem_is_committed(ctrl + 0x7a7u) ||
        MR32(ctrl) != 0x0067b920u) return 0;
    uint32_t devices = MR32(ctrl + 0x7a0u), slot = MR32(ctrl + 0x7a4u);
    if (!devices || devices > UINT32_MAX - 0x467cu || slot >= 2u ||
        !mem_is_committed(devices + 0x4674u) ||
        !mem_is_committed(devices + 0x467bu)) return 0;
    int dipad_owns_device(uint32_t);
    return dipad_owns_device(MR32(devices + 0x4674u + slot * 4u));
}

/* Match the original manager's aggregation side effect: a menu action
 * identifies the last-used controller, rather than leaving it as keyboard.
 * Do not change the saved preferred device or a player controller pointer. */
static void fo2_menu_mark_used(uint32_t mgr){
    if (!mgr || mgr > UINT32_MAX - 0x28u ||
        !mem_is_committed(mgr) || !mem_is_committed(mgr + 0x27u)) return;
    uint32_t n = MR32(mgr + 4u);
    if (n > 3u) return;
    for (uint32_t i = 0; i < n; i++){
        uint32_t ctrl = MR32(mgr + 0x1cu + i * 4u);
        if (fo2_virtual_controller(ctrl)){
            MR32(mgr + 0x10u) = i;
            return;
        }
    }
}

/* Recognize only a virtual-pad profile consisting entirely of the game's
 * untouched keyboard defaults. Earlier unsupported BuildActionMap saved this
 * fallback as a pad profile. Rejecting that load lets the original caller
 * regenerate and save its native controller defaults. Never reject a custom
 * binding, the keyboard's profile, or another device's profile. */
static int fo2_pad_keyboard_fallback(uint32_t ctrl){
    if (!fo2_virtual_controller(ctrl)) return 0;
    const uint32_t table = 0x0069b808u;
    if (!mem_is_committed(table) || !mem_is_committed(table + 319u)) return 0;
    for (unsigned i = 0; i < 20; i++){
        uint32_t a = ctrl + 0x644u + i * 16u, t = table + i * 16u;
        uint32_t key = MR32(a + 4u), expected = MR32(t + 4u);
        /* Also accept the original Nitro/Look Behind defaults, from before
         * the port changed those two default keyboard keys. */
        int old_key = (i == 1u && key == 0x11u) || (i == 4u && key == 0x22u);
        if (MR32(t) != i || MR32(a) != i || (key != expected && !old_key) ||
            MR32(a + 8u) != 0 || MR32(a + 12u) != 0) return 0;
    }
    return 1;
}
#endif
