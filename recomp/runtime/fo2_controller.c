/* Sample once after the normal manager poll, or at the movie loop's poll.
 * sub_0055b490 also runs for controller snapshots, NOT just input frames.
 * Movies aggregate actions in sub_00550270/2b0/300; scripted menus read the
 * raw-key predicate sub_005503f0 from sub_004a87f0. Focused UI controls
 * instead consume the queue written by sub_00550350. Support both native
 * delivery modes without posting keyboard messages or writing key arrays.
 * Gameplay continues to use native device action records (BuildActionMap).
 * --wrap is required: generated callers bypass dispatch_patch. */
#include "fo2_controller.h"
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

static FO2PadMenu menu;
static FO2MenuEvents queue;
static int trace_on(void){
    static int on = -1;
    if (on < 0) on = gamepad_env_flag("FO2_PAD_TRACE", 0);
    return on;
}
/* Read-only diagnostics: menu activity is not proof that the saved racing
 * device was selected. Neither preferred device nor player pointers are
 * modified here. Invalid/unavailable words are reported as ffffffff. */
static uint32_t trace_word(uint32_t addr){
    if (addr > UINT32_MAX - 3u || !mem_is_committed(addr) ||
        !mem_is_committed(addr + 3u)) return UINT32_MAX;
    return MR32(addr);
}
static uint32_t trace_field(uint32_t obj, uint32_t offset){
    return obj && obj <= UINT32_MAX - offset ? trace_word(obj + offset) : UINT32_MAX;
}
static void trace_race_controller(const char *site, uint32_t requested, uint32_t player){
    static unsigned traces;
    if (!trace_on() || traces >= 8) return;
    traces++;
    uint32_t settings = trace_word(0x0069c2d0u);
    uint32_t mgr = trace_word(0x008e844cu);
    uint32_t ctrl = trace_field(player, 0x32cu);
    fprintf(stderr, "[fo2-pad] race assignment site=%s requested=%d saved=%u last=%u preferred=%u player=0x%08x controller=0x%08x vtable=0x%08x virtual=%d\n",
            site, (int32_t)requested, trace_field(settings, 0x34u),
            trace_field(mgr, 0x10u), trace_field(mgr, 0x18u),
            player, ctrl, trace_field(ctrl, 0), fo2_virtual_controller(ctrl));
    uint32_t count = trace_field(mgr, 4);
    if (count > 3u) return;
    for (uint32_t i = 0; i < count; i++){
        uint32_t device = trace_field(mgr, 0x1cu + i * 4u);
        fprintf(stderr, "[fo2-pad] race device index=%u controller=0x%08x vtable=0x%08x virtual=%d",
                i, device, trace_field(device, 0), fo2_virtual_controller(device));
        if (fo2_virtual_controller(device)){
            uint32_t collection = trace_field(device, 0x7a0u);
            uint32_t slot = trace_field(device, 0x7a4u);
            fprintf(stderr, " slot=%u rawX=%d rawZ=%d rawRz=%d bindings(id:key:type:range)=",
                    slot, (int32_t)trace_field(collection, slot * 0x110u),
                    (int32_t)trace_field(collection, slot * 0x110u + 8u),
                    (int32_t)trace_field(collection, slot * 0x110u + 0x14u));
            for (unsigned a = 0; a < 20; a++){
                uint32_t offset = 0x644u + a * 16u;
                fprintf(stderr, " %u:%x:%x:%x", a, trace_field(device, offset + 4u),
                        trace_field(device, offset + 8u), trace_field(device, offset + 12u));
            }
        }
        fputc('\n', stderr);
    }
}
void __real_sub_0045dce0(CPU *c);
void __wrap_sub_0045dce0(CPU *c){
    __real_sub_0045dce0(c);
    trace_race_controller("create-player", UINT32_MAX, c->eax);
}
void __real_sub_0045f9f0(CPU *c);
void __wrap_sub_0045f9f0(CPU *c){
    uint32_t requested = c->eax;
    uint32_t mode = trace_on() ? trace_field(c->edx, 0x464u) : UINT32_MAX;
    __real_sub_0045f9f0(c);
    if (mode != 10u) trace_race_controller("assign-player", requested, c->eax);
}
static int queued_input(uint32_t mgr){
    return mgr && mgr <= UINT32_MAX - 0x154u &&
        mem_is_committed(mgr) && mem_is_committed(mgr + 0x153u) &&
        MR32(mgr + 0x2cu) != 0;
}
uint32_t call_guest(CPU *, uint32_t, int, const uint32_t *);
static void menu_event(CPU *c, uint32_t mgr, unsigned action, int repeat){
    uint32_t vk = fo2_menu_event_vk(action);
    if (!vk) return;
    /* Native enqueue uses EAX=manager and a 16-byte by-value event:
     * {Unicode character, VK, metadata, keyboard flags}. Non-character
     * navigation has character=0. It cannot type letters into a name field.
     * The original routine owns queue bounds/wrapping. Keep caller CPU state
     * intact, including the movie loop's registers and return flags. */
    CPU enqueue = *c;
    enqueue.eax = mgr;
    const uint32_t event[4] = {0, vk, 0, repeat ? 0x40000000u : 0};
    call_guest(&enqueue, 0x00550350u, 4, event);
    fo2_menu_mark_used(mgr);
    static unsigned traces;
    if (trace_on() && traces++ < 24)
        fprintf(stderr, "[fo2-pad] queued UI action=%u vk=0x%x repeat=%d\n", action, vk, repeat);
}
static void sample_menu(CPU *c){
    PadState s = {0};
    if (gamepad_env_flag("NFSU2_PAD", 1)) gamepad_read(&s);
    fo2_menu_sample(&menu, &s);
    uint32_t mgr = mem_is_committed(0x008e844fu) ? MR32(0x008e844cu) : 0;
    int queued = queued_input(mgr);
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    double now = (double)ts.tv_sec + (double)ts.tv_nsec * 1e-9;
    uint32_t events = fo2_menu_events(&queue, &menu, queued,
                                     queued && MR32(mgr + 0x14u) != 0, now);
    for (unsigned action = 8; action <= 13; action++)
        if (events & (1u << action))
            menu_event(c, mgr, action, !(menu.pressed & (1u << action)));
    static int mode_before = -1;
    static unsigned mode_traces;
    if (queued != mode_before){
        mode_before = queued;
        if (trace_on() && mode_traces++ < 12)
            fprintf(stderr, "[fo2-pad] UI delivery=%s manager=0x%08x\n", queued ? "queue" : "poll", mgr);
    }
    static unsigned traces;
    if (menu.pressed && trace_on() && traces++ < 24)
        fprintf(stderr, "[fo2-pad] native menu actions pressed=0x%x held=0x%x\n",
                menu.pressed, menu.held);
}

void __real_sub_00550190(CPU *c);
void __wrap_sub_00550190(CPU *c){
    __real_sub_00550190(c);
    sample_menu(c);
}
void __real_sub_0055b490(CPU *c);
void __wrap_sub_0055b490(CPU *c){
    uint32_t caller = MR32(c->esp);
    __real_sub_0055b490(c);
    /* These two call sites belong to the blocking movie player. Normal
     * frames are sampled by the manager wrapper above. In particular,
     * 0x55e6b2 snapshots a controller and must NOT advance menu edges or
     * enqueue events (which the end-of-frame reset could then discard). */
    if (caller == 0x004c85a5u || caller == 0x004c8695u)
        sample_menu(c);
}

void __real_sub_00550270(CPU *c);
void __wrap_sub_00550270(CPU *c){
    uint32_t action = MR32(c->esp + 4u), mgr = c->ebx;
    __real_sub_00550270(c);
    if (action < 32u && (menu.pressed & (1u << action))){
        c->eax |= 1u;
        fo2_menu_mark_used(mgr);
    }
}
void __real_sub_005502b0(CPU *c);
void __wrap_sub_005502b0(CPU *c){
    uint32_t action = MR32(c->esp + 4u), mgr = c->ebx;
    __real_sub_005502b0(c);
    if (!queued_input(mgr) && action < 32u && (menu.pressed & (1u << action))){
        c->eax |= 1u;
        fo2_menu_mark_used(mgr);
    }
}
void __real_sub_00550300(CPU *c);
void __wrap_sub_00550300(CPU *c){
    uint32_t action = MR32(c->esp + 4u), mgr = c->ebx;
    __real_sub_00550300(c);
    if (!queued_input(mgr) && action < 32u && (menu.held & (1u << action))){
        c->eax |= 0x80u;
        fo2_menu_mark_used(mgr);
    }
}
void __real_sub_00553220(CPU *c);
void __real_sub_005503f0(CPU *c);
void __wrap_sub_005503f0(CPU *c){
    uint32_t vk = c->eax;
    int action = fo2_menu_raw_action(vk);
    __real_sub_005503f0(c);
    /* sub_004a87f0 translates these predicates to the menu script's
     * actions 8..13. This is independent of the +0x2c action-query gate,
     * just like the original raw-key predicate. Do not alter key arrays,
     * synthesize text, or map Delete (the menu's destructive action 2). */
    if (action >= 0 && (menu.pressed & (1u << action))){
        c->eax |= 1u;
        uint32_t mgr = mem_is_committed(0x008e844fu) ? MR32(0x008e844cu) : 0;
        fo2_menu_mark_used(mgr);
        static unsigned traces;
        if (trace_on() && traces++ < 24)
            fprintf(stderr, "[fo2-pad] scripted menu query vk=0x%x action=%d result=0x%x queued=%d\n",
                    vk, action, c->eax, queued_input(mgr));
    }
}
void __wrap_sub_00553220(CPU *c){
    uint32_t ctrl = c->ebx;
    __real_sub_00553220(c);
    if (c->eax && fo2_pad_keyboard_fallback(ctrl)){
        c->eax = 0;                                    /* caller rebuilds and saves */
        static unsigned traces;
        if (trace_on() && traces++ < 4)
            fprintf(stderr, "[fo2-pad] rebuilding keyboard-only fallback profile for virtual controller\n");
    }
}
