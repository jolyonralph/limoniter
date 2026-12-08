; ============================================================================================================
; The game kit's platformer in Z80: the reference rules of GAMEKIT-RULES.md, run on the 48K layer. The rules of
; section 7 are the game's own: the export writes their compiled bytecode (GAMEKIT-BYTECODE.md) and its tables, and
; `dispatch` and `run_code` below interpret it for every event the tick raises. Everything else the game's data
; changes is read from the tables the export writes (kinds, moves, rooms, actors), so a game plays the same here as
; in the reference, tick for tick.
;
; The tick is `gk_step`; its input is `gk_in` (left 1, right 2, up 4, down 8, jump 16, restart-room 128), made
; from the keys by `game_tick`. A tick ends at `gk_tick_end`. B = row and C = column wherever a cell is named.
; ============================================================================================================

F_SOLID         equ     1               ; kind flags (kt_flags)
F_BLOCK         equ     2               ; solid or platform: something to stand on
F_CLIMB         equ     4
F_SLIP          equ     8
F_PICKUP        equ     16
F_DOOR          equ     32

MODE_GROUND     equ     0
MODE_JUMP       equ     1
MODE_FALL       equ     2
MODE_CLIMB      equ     3
MODE_FLY        equ     4
PH_PLAY         equ     0
PH_DYING        equ     1
PH_OVER         equ     2
PH_WON          equ     3
KEY_LEFT        equ     1
KEY_RIGHT       equ     2
KEY_UP          equ     4
KEY_DOWN        equ     8
KEY_JUMP        equ     16
KEY_RESTART     equ     128

EVN_START       equ     0               ; the events (GAMEKIT-BYTECODE.md section 3); 3 is the tick, 14 a variable's change
EVN_ROOM        equ     1
EVN_COMPLETE    equ     2
EVN_EVERY       equ     3
EVN_ATLEAST     equ     4
EVN_ATMOST      equ     5
EVN_TILE        equ     6
EVN_ACTOR       equ     7
EVN_ALLPICK     equ     8
EVN_LANDED      equ     9
EVN_FELL        equ     10
EVN_JUMPED      equ     11
EVN_DIED        equ     12
EVN_TIMER       equ     13
EVN_CROSS       equ     14

VAR_SCORE       equ     0
VAR_LIVES       equ     1
VAR_AIR         equ     2
VAR_KEYS        equ     3

SND_COLLECT     equ     0
SND_EXIT        equ     1
SND_LIFE        equ     2
SND_DIE         equ     3
SND_JUMP        equ     4

MV_WALK         equ     0               ; the `moves` block
MV_CLIMB        equ     1
MV_CSPEED       equ     2
MV_FALL         equ     3
MV_MAXFALL      equ     4
MV_STEER        equ     5
MV_JLEN         equ     6
MV_FTOP         equ     7               ; a jump's fall is measured from its top, not where it took off

ACT_SIZE        equ     12              ; an actor: kind, alive, x, y, x1, y1, x2, y2, direction (+1 towards x2, y2), facing (1 or $FF)
MAX_ACTORS      equ     9               ; the player and these fill the engine's ten sprites

; ---- the game's state: all of it is cleared at the start of a game ----
gk_state        equ     game_vars
gk_x            equ     gk_state                ; the player's box, top left (0 to 248, 0 to 144)
gk_y            equ     gk_x+1
gk_face         equ     gk_y+1                  ; 1 or $FF
gk_mode         equ     gk_face+1
gk_ji           equ     gk_mode+1               ; jump index
gk_adir         equ     gk_ji+1                 ; air direction
gk_ffrom        equ     gk_adir+1               ; fall_from
gk_jleft        equ     gk_ffrom+1              ; jumps left
gk_slide        equ     gk_jleft+1
gk_ab           equ     gk_slide+1              ; the abilities, in the reference's order
gk_ab_fly       equ     gk_ab
gk_ab_dj        equ     gk_ab+1
gk_ab_inv       equ     gk_ab+2
gk_ab_walk      equ     gk_ab+3
gk_ab_jh        equ     gk_ab+4
gk_ab_slow      equ     gk_ab+5
gk_ab_climb     equ     gk_ab+6
gk_room         equ     gk_ab+7
gk_phase        equ     gk_room+1
gk_dying        equ     gk_phase+1
gk_exit_open    equ     gk_dying+1
gk_pickups      equ     gk_exit_open+1          ; word
gk_tick         equ     gk_pickups+2            ; word (the low 16 bits of the reference's tick)
gk_prev         equ     gk_tick+2               ; the last tick's input
gk_in           equ     gk_prev+1
gk_exit_side    equ     gk_in+1                 ; $FF none
gk_pend         equ     gk_exit_side+1          ; the pending outcomes: bit 0 a death, 1 the room complete, 2 won, 3 lost, 4 a teleport
gk_rng          equ     gk_pend+1               ; word
gk_score        equ     gk_rng+2                ; the variables, a word each: score, lives, air, keys, then the game's own
gk_lives        equ     gk_score+2
gk_air          equ     gk_lives+2
gk_keys         equ     gk_air+2
gk_exits        equ     gk_score+32             ; left, right, up, down of this room, then `next`
gk_next         equ     gk_exits+4
gk_rp           equ     gk_next+1               ; word: the room's record
gk_nact         equ     gk_rp+2
gk_ncrum        equ     gk_nact+1
gk_qh           equ     gk_ncrum+1              ; the event queue (a ring of 64): where the next comes from, how many wait
gk_qc           equ     gk_qh+1
gk_handled      equ     gk_qc+1
gk_pstate       equ     gk_handled+1            ; the player's state number
gk_wc           equ     gk_pstate+1             ; the class of event whose rules are being looked for
gk_tele         equ     gk_wc+1                 ; the teleport pending: room, x, y
gk_rcsp         equ     gk_tele+3               ; word: the stack as run_code was entered
gk_rca          equ     gk_rcsp+2               ; scratch of the rule interpreter
gk_rcb          equ     gk_rca+1
gk_rcv          equ     gk_rcb+1
gk_rct          equ     gk_rcv+1                ; word
gk_ev           equ     gk_rct+2                ; the event being handled: type, then what it carries (8 bytes)
gk_timers       equ     gk_ev+8                 ; four words: ticks left, 0 stopped
gk_timed        equ     gk_timers+8             ; 8 x (ability + 1 or 0 if free, the value it had, ticks left word)
gk_every        equ     gk_timed+32             ; for each `every` rule: the tick number mod its period (a word)
gk_xs           equ     gk_every+128            ; the extra counters on the status bar: the values shown (two words)
gk_xforce       equ     gk_xs+4                 ; 1: draw them all
gk_place        equ     gk_xforce+1             ; 1: the player is placed at gk_px, gk_py
gk_px           equ     gk_place+1
gk_py           equ     gk_px+1
gk_dir          equ     gk_py+1                 ; right - left: 0, 1 or $FF
gk_dy           equ     gk_dir+1
gk_landed       equ     gk_dy+1
gk_ny           equ     gk_landed+1
gk_wrow         equ     gk_ny+1
gk_wc0          equ     gk_wrow+1
gk_wc1          equ     gk_wc0+1
gk_wmask        equ     gk_wc1+1
gk_wice         equ     gk_wmask+1
gk_c0           equ     gk_wice+1               ; the cells a box covers
gk_c1           equ     gk_c0+1
gk_r0           equ     gk_c1+1
gk_r1           equ     gk_r0+1
gk_s0           equ     gk_r1+1                 ; scratch
gk_s1           equ     gk_s0+1
gk_s2           equ     gk_s1+1
gk_s3           equ     gk_s2+1
gk_s4           equ     gk_s3+1
gk_s5           equ     gk_s4+1
gk_s6           equ     gk_s5+1
gk_s7           equ     gk_s6+1
gk_aidx         equ     gk_s7+1                 ; the actors' own rules: the actor being run, how many, where in its kind's list, where it ends
gk_acnt         equ     gk_aidx+1
gk_apos         equ     gk_acnt+1
gk_aend         equ     gk_apos+1
gk_mw           equ     gk_aend+1               ; the actor a rule moves: its box (w, h), whether it is a lift
gk_mh           equ     gk_mw+1
gk_mlift        equ     gk_mh+1
gk_mfloor       equ     gk_mlift+1              ; the move: walking (1) or moving, its mode, pixels left, the direction of a step
gk_mmode        equ     gk_mfloor+1
gk_mby          equ     gk_mmode+1
gk_mdir         equ     gk_mby+1
gk_mdx          equ     gk_mdir+1               ; towards or away: the signs along x and y
gk_mdy          equ     gk_mdx+1
gk_mmv          equ     gk_mdy+1                ; whether a free move moved
gk_mtx          equ     gk_mmv+1                ; the patrol point being gone to
gk_mty          equ     gk_mtx+1
gk_mride        equ     gk_mty+1                ; a lift's step: the player rides it, was inside it
gk_mwas         equ     gk_mride+1
gk_crum         equ     gk_mwas+1               ; crumbling cells: 32 x (index low, index high, ticks)
gk_actors       equ     gk_crum+96
gk_state_end    equ     gk_actors+MAX_ACTORS*ACT_SIZE
KT              equ     (gk_state_end+255) & $FF00      ; the kinds' tables in RAM, 64 bytes each: flags, fx, conveyor, crumble
KT_HI           equ     KT >> 8
QUEUE           equ     KT+256                  ; the event queue: 64 x 8 bytes (type, what it carries)
QUEUE_HI        equ     QUEUE >> 8
gk_end          equ     QUEUE+512

; ============================================================================================================
; Start: the game's tables to RAM, then a new game.
; ============================================================================================================
game_init:
        if      MUSIC
        call    mu_init
        endif
        ld      hl,kt_flags_src
        ld      de,KT
        ld      bc,32
        ldir
        ld      hl,kt_fx_src
        ld      de,KT+64
        ld      bc,32
        ldir
        ld      hl,kt_conv_src
        ld      de,KT+128
        ld      bc,32
        ldir
        ld      hl,kt_crum_src
        ld      de,KT+192
        ld      bc,32
        ldir

; The state as State::new makes it: counters at their start, abilities at their starts, room 0 entered.
gk_new_game:
        ld      hl,gk_state
        ld      de,gk_state+1
        ld      bc,gk_state_end-gk_state-1
        ld      (hl),0
        ldir
        ld      hl,var_init
        ld      de,gk_score
        ld      bc,32
        ldir
        ld      hl,(game_seed)
        ld      (gk_rng),hl
        ld      a,$FF
        ld      (gk_exit_side),a
        ld      a,1
        ld      (gk_face),a
        ld      (gk_xforce),a
        call    reset_abilities
        ld      a,EVN_START             ; the game's rules start before the first room is entered
        call    raise0
        call    drain
        xor     a
        ld      (gk_place),a
        call    enter_room
        call    outcomes
        jp      gk_sync

; The abilities back to their starts, no timed abilities, the player's state 0.
reset_abilities:
        xor     a
        ld      (gk_pstate),a
        ld      hl,gk_timed
        ld      de,gk_timed+1
        ld      bc,31
        ld      (hl),a
        ldir
        ld      (gk_ab_fly),a
        ld      (gk_ab_dj),a
        ld      (gk_ab_inv),a
        ld      (gk_ab_slow),a
        ld      a,(moves+MV_WALK)
        ld      (gk_ab_walk),a
        ld      a,100
        ld      (gk_ab_jh),a
        ld      a,(moves+MV_CLIMB)
        ld      (gk_ab_climb),a
        ret

; ============================================================================================================
; The keys to the reference's input byte, and the tick.
; ============================================================================================================
game_tick:
        ld      a,(input_bits)
        ld      c,a
        xor     a
        bit     IN_RIGHT,c
        jr      z,.a
        or      KEY_RIGHT
.a:     bit     IN_LEFT,c
        jr      z,.b
        or      KEY_LEFT
.b:     bit     IN_DOWN,c
        jr      z,.c
        or      KEY_DOWN
.c:     bit     IN_UP,c
        jr      z,.d
        or      KEY_UP
.d:     bit     IN_FIRE,c
        jr      z,.e
        or      KEY_JUMP
.e:     ld      (gk_in),a
        ld      a,(gk_phase)
        cp      PH_OVER
        jr      c,gk_step
        ld      a,(input_new)           ; the game is over or won: fire starts a new one
        bit     IN_FIRE,a
        jr      z,gk_step
        jp      gk_new_game

gk_step:
        call    gk_body
gk_tick_end:
        ret

; One tick (section 6).
gk_body:
        ld      a,(gk_in)
        and     KEY_RESTART
        jr      z,.normal
        ld      a,(gk_phase)
        cp      PH_OVER
        jr      nc,.normal
        call    tick_inc                ; 0: the room starts again
        xor     a
        ld      (gk_phase),a
        call    reset_abilities
        call    enter_here
        call    outcomes
        jr      .end
.normal:
        ld      a,(gk_phase)
        cp      PH_OVER
        ret     nc                      ; game over, won: nothing at all
        and     a
        jr      z,.play
        call    tick_inc                ; dying
        ld      a,(gk_dying)
        cp      2
        jr      c,.finish
        dec     a
        ld      (gk_dying),a
        jp      gk_sync
.finish:
        call    finish_death
        jp      gk_sync
.play:
        call    tick_inc
        call    timers_step             ; 1: the timers and the timed abilities
        ld      a,EVN_EVERY             ; 2: the tick's own rules
        call    raise0
        call    drain
        call    player_tick             ; 3
        ld      a,(gk_exit_side)        ; 4
        inc     a
        call    nz,leave_room
        call    touch_cells             ; 5
        call    move_actors             ; 6
        call    touch_actors
        call    drain                   ; 7
        call    outcomes                ; 8
.end:   ld      a,(gk_in)               ; 9
        ld      (gk_prev),a
        jp      gk_sync

; The room entered again at its start.
enter_here:
        xor     a
        ld      (gk_place),a
        ld      a,(gk_room)
        jp      enter_room

finish_death:
        ld      hl,(gk_lives)
        ld      a,h
        or      l
        jr      nz,.again
        ld      a,PH_OVER
        ld      (gk_phase),a
        ld      hl,txt_over
        jp      show_text
.again: xor     a
        ld      (gk_phase),a
        call    reset_abilities
        call    enter_here
        jp      outcomes

; HL = 0-terminated text: shown on the status bar's name row.
show_text:
        push    hl
        ld      a,$47
        ld      (txt_attr),a
        ld      bc,STATUS_NAME_AT
        call    print_at
        pop     hl
        jp      print_str

; The tick number, the tick mod each `every` rule's number and each actor kind's tick mod its period, all one more.
tick_inc:
        ld      hl,(gk_tick)
        inc     hl
        ld      (gk_tick),hl
        ld      a,(every_n)
        and     a
        jr      z,.noevery
        ld      b,a
        ld      ix,gk_every
        ld      iy,every_period
.e:     ld      l,(ix+0)
        ld      h,(ix+1)
        inc     hl
        ld      a,(iy+0)
        xor     l
        jr      nz,.keep
        ld      a,(iy+1)
        xor     h
        jr      nz,.keep
        ld      hl,0
.keep:  ld      (ix+0),l
        ld      (ix+1),h
        inc     ix
        inc     ix
        inc     iy
        inc     iy
        djnz    .e
.noevery:
        ret

; Section 6, step 1: each running timer goes down by 1 and raises its event at 0; each timed ability too, and at
; 0 the ability gets back the value it had.
timers_step:
        ld      b,0
        ld      hl,gk_timers
.t:     ld      e,(hl)
        inc     hl
        ld      d,(hl)
        ld      a,d
        or      e
        jr      z,.nt
        dec     de
        ld      (hl),d
        dec     hl
        ld      (hl),e
        inc     hl
        ld      a,d
        or      e
        jr      nz,.nt
        push    bc
        push    hl
        ld      a,EVN_TIMER
        ld      c,0
        ld      d,0
        call    raise                   ; B = the timer
        pop     hl
        pop     bc
.nt:    inc     hl
        inc     b
        ld      a,b
        cp      4
        jr      c,.t
        ld      ix,gk_timed
        ld      b,8
.a:     ld      a,(ix+0)
        and     a
        jr      z,.next
        ld      l,(ix+2)
        ld      h,(ix+3)
        ld      a,h
        or      l
        jr      z,.zero
        dec     hl
        ld      (ix+2),l
        ld      (ix+3),h
        ld      a,h
        or      l
        jr      nz,.next
.zero:  ld      a,(ix+0)
        dec     a
        ld      e,a
        ld      d,0
        ld      hl,gk_ab
        add     hl,de
        ld      a,(ix+1)
        ld      (hl),a
        ld      (ix+0),0
.next:  ld      de,4
        add     ix,de
        djnz    .a
        ret

; ============================================================================================================
; Cells.
; ============================================================================================================

; The map address of a cell: B = row, C = column -> HL.
cell_ptr:
        ld      a,b
        and     7
        rrca
        rrca
        rrca
        or      c
        ld      l,a
        ld      a,b
        rrca
        rrca
        rrca
        and     3
        add     a,MAP_HI
        ld      h,a
        ret

; The kind in a cell (0 outside the room): B = row, C = column -> A. Keeps BC.
kind_at:
        ld      a,c
        cp      32
        jr      nc,.out
        ld      a,b
        cp      20
        jr      nc,.out
        call    cell_ptr
        ld      a,(hl)
        ret
.out:   xor     a
        ret

; The flags of the kind in a cell. Keeps BC.
cell_flags:
        call    kind_at
        ld      l,a
        ld      h,KT_HI
        ld      a,(hl)
        ret

; Carry if the cell holds the player up from above: something to stand on, or the top of a ladder. Keeps BC, DE.
supports_cell:
        call    cell_flags
        bit     1,a
        jr      nz,.yes
        bit     2,a
        jr      z,.no
        dec     b
        call    cell_flags
        inc     b
        bit     2,a
        jr      nz,.no
.yes:   scf
        ret
.no:    and     a
        ret

; The player standing: D = x, E = y: on a cell or on a lift. Keeps DE.
grounded:
        call    cell_grounded
        ret     c
        jp      lift_under

; Carry if (y + 16) is on a cell boundary and a cell under the box supports.
cell_grounded:
        ld      a,e
        add     a,16
        ld      c,a
        and     7
        jr      nz,.no
        ld      a,c
        rrca
        rrca
        rrca
        and     31
        cp      20
        jr      nc,.no
        ld      b,a
        ld      a,d
        add     a,7
        rrca
        rrca
        rrca
        and     31
        ld      (gk_s0),a
        ld      a,d
        rrca
        rrca
        rrca
        and     31
        ld      c,a
.col:   call    supports_cell
        ret     c
        ld      a,(gk_s0)
        cp      c
        jr      z,.no
        inc     c
        jr      .col
.no:    and     a
        ret

grounded_player:
        ld      a,(gk_x)
        ld      d,a
        ld      a,(gk_y)
        ld      e,a
        jr      grounded

cell_grounded_player:
        ld      a,(gk_x)
        ld      d,a
        ld      a,(gk_y)
        ld      e,a
        jr      cell_grounded

; The box at D = x, E = y has a lift under its feet: carry. Keeps DE.
lift_under:
        ld      a,(has_lifts)
        and     a
        ret     z
        ld      a,(gk_nact)
        and     a
        ret     z
        push    ix
        ld      b,a
        ld      a,e
        add     a,16
        ld      c,a                     ; the feet
        ld      ix,gk_actors
.next:  ld      a,(ix+1)
        and     a
        jp      z,.skip
        ld      a,(ix+3)
        cp      c
        jp      nz,.skip
        push    bc
        push    de
        ld      a,(ix+0)
        add     a,a
        add     a,a
        add     a,a
        ld      l,a
        ld      h,0
        ld      de,actor_kinds
        add     hl,de
        pop     de
        pop     bc
        ld      a,(hl)                  ; a lift?
        and     a
        jp      z,.skip
        inc     hl
        inc     hl
        inc     hl
        ld      a,(ix+2)                ; the box's x < the lift's x + w
        add     a,(hl)
        jp      c,.c1
        ld      l,a
        ld      a,d
        cp      l
        jp      nc,.skip
.c1:    ld      a,d                     ; the lift's x < the box's x + 8
        add     a,8
        ld      l,a
        ld      a,(ix+2)
        cp      l
        jp      nc,.skip
        pop     ix
        scf
        ret
.skip:  push    de
        ld      de,ACT_SIZE
        add     ix,de
        pop     de
        djnz    .next
        pop     ix
        and     a
        ret

; The cells a box covers: D = x, E = y, B = width - 1, C = height - 1 -> gk_c0, gk_c1, gk_r0, gk_r1.
box_cells:
        ld      a,d
        rrca
        rrca
        rrca
        and     31
        ld      (gk_c0),a
        ld      a,d
        add     a,b
        rrca
        rrca
        rrca
        and     31
        ld      (gk_c1),a
        ld      a,e
        rrca
        rrca
        rrca
        and     31
        ld      (gk_r0),a
        ld      a,e
        add     a,c
        rrca
        rrca
        rrca
        and     31
        ld      (gk_r1),a
        ret

; Carry if a box (as for box_cells) overlaps a solid cell. Keeps DE.
box_solid:
        call    box_cells
        ld      a,(gk_r0)
        ld      b,a
.row:   ld      a,(gk_c0)
        ld      c,a
.col:   call    cell_flags
        rrca
        ret     c
        ld      a,(gk_c1)
        cp      c
        jr      z,.next
        inc     c
        jr      .col
.next:  ld      a,(gk_r1)
        cp      b
        jr      z,.none
        inc     b
        jr      .row
.none:  and     a
        ret

; A cell changed: B = row, C = column, A = the new kind. The picture follows at the next render; the count of pickups
; is kept, and the last one raises AllPickupsCollected.
set_cell:
        ld      (gk_s2),a
        push    bc
        call    kind_at
        ld      l,a
        ld      h,KT_HI
        ld      a,(hl)
        and     F_PICKUP
        ld      d,a                     ; D: the old kind was a pickup
        ld      a,(gk_s2)
        ld      l,a
        ld      a,(hl)
        and     F_PICKUP
        ld      e,a                     ; E: the new one is
        pop     bc
        ld      a,(gk_s2)
        push    de
        call    queue_cell
        pop     de
        ld      a,d
        and     a
        jr      z,.oldnot
        ld      a,e
        and     a
        ret     nz
        ld      hl,(gk_pickups)
        ld      a,h
        or      l
        jr      z,.zero
        dec     hl
.zero:  ld      (gk_pickups),hl
        ld      a,h
        or      l
        ret     nz
        ld      a,EVN_ALLPICK
        jp      raise0
.oldnot:
        ld      a,e
        and     a
        ret     z
        ld      hl,(gk_pickups)
        inc     hl
        ld      (gk_pickups),hl
        ret

; ============================================================================================================
; The event queue (section 6): events raised go to the back of a ring of 64 entries of 8 bytes (the type, then
; what it carries); `drain` handles up to 32 from the front and runs the rules of each (`dispatch`).
; ============================================================================================================

; HL = the address of a free entry, and carry, or no carry when 64 are waiting (the event is lost). Keeps BC, DE.
q_alloc:
        ld      a,(gk_qc)
        cp      64
        ret     nc
        ld      l,a
        inc     a
        ld      (gk_qc),a
        ld      a,(gk_qh)
        add     a,l
        and     63
        ld      l,a
        ld      h,0
        add     hl,hl
        add     hl,hl
        add     hl,hl
        ld      a,h
        add     a,QUEUE_HI
        ld      h,a
        scf
        ret

; An event with nothing it carries, or A = the type, B, C, D what it carries (tile: index low, index high, kind;
; actor: its number, 0, its kind; timer: its number).
raise0: ld      bc,0
        ld      d,0
raise:  ld      e,a
        call    q_alloc
        ret     nc
        ld      (hl),e
        inc     l
        ld      (hl),b
        inc     l
        ld      (hl),c
        inc     l
        ld      (hl),d
        ret

; The same, keeping every register (for the places in the player's tick).
raise_keep:
        push    bc
        push    de
        push    hl
        call    raise0
        pop     hl
        pop     de
        pop     bc
        ret

; A variable changed: A = the variable, BC = the value it had, DE = the value it has.
raise_cross:
        push    af
        call    q_alloc
        jr      nc,.full
        pop     af
        ld      (hl),EVN_CROSS
        inc     l
        ld      (hl),a
        inc     l
        ld      (hl),c
        inc     l
        ld      (hl),b
        inc     l
        ld      (hl),e
        inc     l
        ld      (hl),d
        ret
.full:  pop     af
        ret

drain:  push    ix
        push    iy
        xor     a
        ld      (gk_handled),a
.next:  ld      a,(gk_qc)
        and     a
        jr      z,.done
        ld      a,(gk_handled)
        cp      32
        jr      nc,.done
        inc     a
        ld      (gk_handled),a
        ld      a,(gk_qh)
        ld      l,a
        inc     a
        and     63
        ld      (gk_qh),a
        ld      a,(gk_qc)
        dec     a
        ld      (gk_qc),a
        ld      h,0
        add     hl,hl
        add     hl,hl
        add     hl,hl
        ld      a,h
        add     a,QUEUE_HI
        ld      h,a
        ld      de,gk_ev
        ld      bc,8
        ldir
        call    dispatch
        jr      .next
.done:  xor     a
        ld      (gk_qh),a
        ld      (gk_qc),a
        pop     iy
        pop     ix
        ret

; ============================================================================================================
; The rules (GAMEKIT-BYTECODE.md): the event in gk_ev goes to every rule of the table, in order, whose event it
; is, whose scope holds and whose arguments match; each runs its code.
; ============================================================================================================
dispatch:
        ld      a,(gk_ev)
        cp      EVN_TILE
        jr      nz,.notile
        ld      a,(gk_ev+2)             ; a cell that has changed since is dropped
        add     a,MAP_HI
        ld      h,a
        ld      a,(gk_ev+1)
        ld      l,a
        ld      a,(gk_ev+3)
        cp      (hl)
        ret     nz
        jr      .go
.notile:
        cp      EVN_ACTOR
        jr      nz,.go
        ld      a,(gk_ev+1)             ; an actor that has gone is dropped
        call    actor_addr
        inc     hl
        ld      a,(hl)
        and     a
        ret     z
.go:    ld      a,(gk_ev)
        ld      e,a
        ld      d,0
        ld      hl,ev_present
        add     hl,de
        ld      a,(hl)
        and     a
        ret     z                       ; no rule of the game answers it
        ld      a,(gk_ev)
        ld      (gk_wc),a
        ld      a,(rules_n)
        ld      c,a
        ld      b,0
        ld      hl,rule_class
.find:  ld      a,b
        or      c
        ret     z
        ld      a,(gk_wc)
        cpir
        ret     nz
        push    hl
        push    bc
        call    rule_try
        pop     bc
        pop     hl
        jr      .find

; HL = just after a rule's class in the table: the rule runs if its scope and arguments say so.
rule_try:
        ld      de,rule_class+1
        and     a
        sbc     hl,de
        add     hl,hl
        add     hl,hl
        add     hl,hl
        ld      de,rules
        add     hl,de
        push    hl
        pop     iy
        ld      a,(iy+0)                ; the scope
        and     a
        jr      z,.scoped
        cp      1
        jr      nz,.notroom
        ld      a,(gk_room)
        cp      (iy+1)
        ret     nz
        jr      .scoped
.notroom:
        cp      2
        jr      nz,.notkind
        ld      a,(gk_ev)
        cp      EVN_TILE
        ret     nz
        jr      .kind
.notkind:
        cp      3
        ret     nz
        ld      a,(gk_ev)
        cp      EVN_ACTOR
        ret     nz
.kind:  ld      a,(gk_ev+3)
        cp      (iy+1)
        ret     nz
.scoped:
        ld      a,(iy+2)                ; the arguments of the event
        cp      EVN_EVERY
        jr      nz,.notevery
        ld      a,(iy+3)                ; the `every` number of this rule, 255 for none
        cp      $FF
        ret     z
        add     a,a
        ld      l,a
        ld      h,0
        ld      de,gk_every
        add     hl,de
        ld      a,(hl)
        inc     hl
        or      (hl)
        ret     nz
        jr      .run
.notevery:
        cp      EVN_ATLEAST
        jr      nz,.notleast
        ld      a,(gk_ev+1)
        cp      (iy+3)
        ret     nz
        ld      e,(iy+4)                ; old < v <= new
        ld      d,(iy+5)
        ld      hl,(gk_ev+2)
        ex      de,hl
        and     a
        sbc     hl,de                   ; v - old
        ret     c
        ret     z
        ld      e,(iy+4)
        ld      d,(iy+5)
        ld      hl,(gk_ev+4)
        and     a
        sbc     hl,de                   ; new - v
        ret     c
        jr      .run
.notleast:
        cp      EVN_ATMOST
        jr      nz,.notmost
        ld      a,(gk_ev+1)
        cp      (iy+3)
        ret     nz
        ld      e,(iy+4)                ; old > v >= new
        ld      d,(iy+5)
        ld      hl,(gk_ev+2)
        and     a
        sbc     hl,de                   ; old - v
        ret     c
        ret     z
        ld      hl,(gk_ev+4)
        ex      de,hl
        and     a
        sbc     hl,de                   ; v - new
        ret     c
        jr      .run
.notmost:
        cp      EVN_TIMER
        jr      nz,.run
        ld      a,(gk_ev+1)
        cp      (iy+3)
        ret     nz
.run:   ld      l,(iy+6)
        ld      h,(iy+7)
        ld      de,rule_code
        add     hl,de
        push    hl
        pop     ix

; Runs the code at IX to its END, or to a condition that fails. The values wait on the stack.
run_code:
        ld      (gk_rcsp),sp
rc_loop:
        ld      a,(ix+0)
        inc     ix
        cp      $54
        jr      nc,rc_end
        add     a,a
        ld      e,a
        ld      d,0
        ld      hl,rc_table
        add     hl,de
        ld      e,(hl)
        inc     hl
        ld      d,(hl)
        ex      de,hl
        jp      (hl)
rc_end: ld      sp,(gk_rcsp)
        ret

rc_pf:  push    hl
        jp      rc_loop

op_push8:
        ld      l,(ix+0)
        inc     ix
        ld      h,0
        push    hl
        jp      rc_loop
op_push16:
        ld      l,(ix+0)
        ld      h,(ix+1)
        inc     ix
        inc     ix
        push    hl
        jp      rc_loop
op_var: ld      a,(ix+0)
        inc     ix
        add     a,a
        ld      e,a
        ld      d,0
        ld      hl,gk_score
        add     hl,de
        ld      e,(hl)
        inc     hl
        ld      d,(hl)
        push    de
        jp      rc_loop
op_abil:
        ld      e,(ix+0)
        inc     ix
        ld      d,0
        ld      hl,gk_ab
        add     hl,de
        ld      l,(hl)
        ld      h,0
        push    hl
        jp      rc_loop
op_room:
        ld      a,(gk_room)
        jr      rc_byte
op_pstate:
        ld      a,(gk_pstate)
        jr      rc_byte
op_exit:
        ld      a,(gk_exit_open)
        and     a
        jr      z,rc_byte
        ld      a,1
rc_byte:
        ld      l,a
        ld      h,0
        push    hl
        jp      rc_loop
op_rnd: ld      hl,(gk_rng)             ; x ^= x << 7; x ^= x >> 9; x ^= x << 8; the high byte
        ld      a,l
        and     1
        rrca
        ld      c,a
        ld      a,h
        rrca
        and     $80
        ld      b,a
        ld      a,l
        srl     a
        or      b
        ld      b,a
        ld      a,l
        xor     c
        ld      l,a
        ld      a,h
        xor     b
        ld      h,a
        ld      a,h
        srl     a
        xor     l
        ld      l,a
        ld      a,h
        xor     l
        ld      h,a
        ld      (gk_rng),hl
        ld      l,h
        ld      h,0
        push    hl
        jp      rc_loop
op_eq:  pop     de
        pop     hl
        and     a
        sbc     hl,de
        ld      hl,0
        jp      nz,rc_pf
        inc     l
        jp      rc_pf
op_ne:  pop     de
        pop     hl
        and     a
        sbc     hl,de
        ld      hl,0
        jp      z,rc_pf
        inc     l
        jp      rc_pf
op_lt:  pop     de
        pop     hl
        and     a
        sbc     hl,de
        ld      hl,0
        jp      nc,rc_pf
        inc     l
        jp      rc_pf
op_le:  pop     de
        pop     hl
        and     a
        sbc     hl,de
        ld      hl,1
        jp      c,rc_pf
        jp      z,rc_pf
        dec     l
        jp      rc_pf
op_gt:  pop     de
        pop     hl
        and     a
        sbc     hl,de
        ld      hl,0
        jp      c,rc_pf
        jp      z,rc_pf
        inc     l
        jp      rc_pf
op_ge:  pop     de
        pop     hl
        and     a
        sbc     hl,de
        ld      hl,0
        jp      c,rc_pf
        inc     l
        jp      rc_pf
op_add: pop     de
        pop     hl
        add     hl,de
        jp      nc,rc_pf
        ld      hl,$FFFF
        jp      rc_pf
op_sub: pop     de
        pop     hl
        and     a
        sbc     hl,de
        jp      nc,rc_pf
        ld      hl,0
        jp      rc_pf
op_req: pop     hl
        ld      a,h
        or      l
        jp      z,rc_end
        jp      rc_loop
op_setv:
        pop     hl
        ld      a,(ix+0)
        inc     ix
        call    setvar
        jp      rc_loop
op_seta:
        pop     hl
        ld      a,h
        and     a
        jr      z,.in
        ld      l,255
.in:    ld      c,l
        ld      a,(ix+0)
        inc     ix
        cp      7
        jp      nc,rc_loop
        ld      e,a
        ld      d,0
        ld      hl,gk_ab
        add     hl,de
        ld      (hl),c
        jp      rc_loop
op_timeda:
        pop     hl
        ld      (gk_rct),hl             ; the ticks
        pop     hl
        ld      a,h
        and     a
        jr      z,.in
        ld      l,255
.in:    ld      a,l
        ld      (gk_rcv),a              ; the value
        ld      a,(ix+0)
        inc     ix
        cp      7
        jp      nc,rc_loop
        ld      (gk_rca),a
        inc     a                       ; its place in the table is marked by the ability + 1
        ld      hl,gk_timed
        ld      b,8
.f1:    cp      (hl)
        jr      z,.have
        inc     hl
        inc     hl
        inc     hl
        inc     hl
        djnz    .f1
        ld      hl,gk_timed
        ld      b,8
.f2:    ld      a,(hl)
        and     a
        jr      z,.new
        inc     hl
        inc     hl
        inc     hl
        inc     hl
        djnz    .f2
        jp      rc_loop                 ; eight are timed already: nothing at all
.new:   ld      a,(gk_rca)
        inc     a
        ld      (hl),a
        inc     hl
        ex      de,hl
        ld      a,(gk_rca)
        ld      c,a
        ld      b,0
        ld      hl,gk_ab
        add     hl,bc
        ld      a,(hl)                  ; the value it has now is remembered
        ex      de,hl
        ld      (hl),a
        inc     hl
        jr      .ticks
.have:  inc     hl
        inc     hl
.ticks: ld      de,(gk_rct)
        ld      (hl),e
        inc     hl
        ld      (hl),d
        ld      a,(gk_rca)
        ld      c,a
        ld      b,0
        ld      hl,gk_ab
        add     hl,bc
        ld      a,(gk_rcv)
        ld      (hl),a
        jp      rc_loop
op_state:
        ld      a,(ix+0)
        inc     ix
        ld      hl,state_n
        cp      (hl)
        jp      nc,rc_loop
        ld      (gk_pstate),a
        add     a,a
        ld      e,a
        ld      d,0
        ld      hl,state_ptrs
        add     hl,de
        ld      e,(hl)
        inc     hl
        ld      d,(hl)
        ex      de,hl
        ld      b,(hl)
        inc     hl
        ld      a,b
        and     a
        jp      z,rc_loop
.s:     ld      a,(hl)
        inc     hl
        ld      c,(hl)
        inc     hl
        cp      7
        jr      nc,.skip
        push    hl
        ld      e,a
        ld      d,0
        ld      hl,gk_ab
        add     hl,de
        ld      (hl),c
        pop     hl
.skip:  djnz    .s
        jp      rc_loop
op_exitopen:
        ld      a,1
        ld      (gk_exit_open),a
        jp      rc_loop
op_exitshut:
        xor     a
        ld      (gk_exit_open),a
        jp      rc_loop
op_doors:
        ld      b,0
.row:   ld      c,0
.col:   call    cell_flags
        and     F_DOOR
        jr      z,.next
        push    bc
        xor     a
        call    set_cell
        pop     bc
.next:  inc     c
        ld      a,c
        cp      32
        jr      c,.col
        inc     b
        ld      a,b
        cp      20
        jr      c,.row
        jp      rc_loop
op_tile:
        ld      a,(ix+0)
        inc     ix
        ld      b,a
        ld      a,(gk_ev)
        cp      EVN_TILE
        jp      nz,rc_loop
        ld      a,b
        jr      rc_here
op_collect:
        ld      a,(gk_ev)
        cp      EVN_TILE
        jp      nz,rc_loop
        xor     a
rc_here:
        ld      hl,kind_count           ; a kind the game doesn't have is ignored
        cp      (hl)
        jp      nc,rc_loop
        ld      de,(gk_ev+1)            ; the cell: index low, index high
        push    af
        ld      a,e
        and     31
        ld      c,a
        ld      a,e
        rlca
        rlca
        rlca
        and     7
        ld      b,a
        ld      a,d
        add     a,a
        add     a,a
        add     a,a
        or      b
        ld      b,a
        pop     af
        call    set_cell
        jp      rc_loop
op_tileat:
        ld      c,(ix+0)
        ld      b,(ix+1)
        ld      a,(ix+2)
        inc     ix
        inc     ix
        inc     ix
        ld      e,a
        ld      a,c
        cp      32
        jp      nc,rc_loop
        ld      a,b
        cp      20
        jp      nc,rc_loop
        ld      a,e
        ld      hl,kind_count
        cp      (hl)
        jp      nc,rc_loop
        call    set_cell
        jp      rc_loop
op_remove:
        ld      a,(gk_ev)
        cp      EVN_ACTOR
        jp      nz,rc_loop
        ld      a,(gk_ev+1)
        call    actor_addr
        inc     hl
        ld      (hl),0
        jp      rc_loop
op_actor:
        pop     de                      ; y
        pop     hl                      ; x
        ld      a,l
        ld      (gk_rca),a
        ld      a,e
        ld      (gk_rcb),a
        ld      c,(ix+0)
        inc     ix
        ld      a,c
        cp      GK_AKINDS
        jp      nc,rc_loop
        ld      a,(gk_nact)
        cp      MAX_ACTORS
        jp      nc,rc_loop
        call    actor_addr
        ld      (hl),c
        inc     hl
        ld      (hl),1
        inc     hl
        ld      a,(gk_rca)
        ld      (hl),a
        inc     hl
        ld      a,(gk_rcb)
        ld      (hl),a
        inc     hl
        ld      a,(gk_rca)
        ld      (hl),a
        inc     hl
        ld      a,(gk_rcb)
        ld      (hl),a
        inc     hl
        ld      a,(gk_rca)
        ld      (hl),a
        inc     hl
        ld      a,(gk_rcb)
        ld      (hl),a
        inc     hl
        ld      a,(gk_rca)
        ld      (hl),a
        inc     hl
        ld      a,(gk_rcb)
        ld      (hl),a
        inc     hl
        ld      (hl),1
        inc     hl
        ld      (hl),1                  ; facing right
        ld      hl,gk_nact
        inc     (hl)
        ld      a,(hl)
        inc     a
        ld      (sprite_count),a
        jp      rc_loop
op_teleport:
        pop     de                      ; y
        pop     hl                      ; x
        ld      a,(ix+0)
        inc     ix
        cp      GK_ROOMS
        jp      nc,rc_loop
        ld      (gk_tele),a
        ld      a,l
        ld      (gk_tele+1),a
        ld      a,e
        ld      (gk_tele+2),a
        ld      hl,gk_pend
        set     4,(hl)
        jp      rc_loop
op_sound:
        ld      e,(ix+0)
        inc     ix
        ld      d,0
        ld      hl,snd_map
        add     hl,de
        ld      a,(hl)
        cp      $FF
        jp      z,rc_loop
        call    play_effect
        jp      rc_loop
op_music:
        ld      e,(ix+0)
        inc     ix
        if      MUSIC
        ld      d,0
        ld      hl,mu_map
        add     hl,de
        ld      a,(hl)
        cp      $FF
        jp      z,rc_loop
        call    mu_play
        endif
        jp      rc_loop
op_msg: ld      a,(ix+0)
        inc     ix
        add     a,a
        ld      e,a
        ld      d,0
        ld      hl,msg_ptrs
        add     hl,de
        ld      e,(hl)
        inc     hl
        ld      d,(hl)
        ex      de,hl
        call    show_text
        jp      rc_loop
op_border:
        ld      a,(ix+0)
        inc     ix
        ld      b,10
        call    flash_border
        jp      rc_loop
op_tstart:
        pop     de
        ld      a,(ix+0)
        inc     ix
        cp      4
        jp      nc,rc_loop
        add     a,a
        ld      c,a
        ld      b,0
        ld      hl,gk_timers
        add     hl,bc
        ld      (hl),e
        inc     hl
        ld      (hl),d
        jp      rc_loop
op_tstop:
        ld      a,(ix+0)
        inc     ix
        cp      4
        jp      nc,rc_loop
        add     a,a
        ld      c,a
        ld      b,0
        ld      hl,gk_timers
        add     hl,bc
        ld      (hl),0
        inc     hl
        ld      (hl),0
        jp      rc_loop
op_die: ld      hl,gk_pend
        set     0,(hl)
        jp      rc_loop
op_done:
        ld      hl,gk_pend
        set     1,(hl)
        jp      rc_loop
op_win: ld      hl,gk_pend
        set     2,(hl)
        jp      rc_loop
op_lose:
        ld      hl,gk_pend
        set     3,(hl)
        jp      rc_loop

; ---- the actors' own words: the actor of the event being run is the one that moves or is asked about ----

; IY = the actor of the event being run, and gk_mw, gk_mh, gk_mlift its kind's box and lift flag. Carry: there is none.
ctx_actor:
        ld      a,(gk_ev)
        cp      EVN_ACTOR
        jp      nz,.none
        ld      a,(gk_ev+1)
        call    actor_addr
        push    hl
        pop     iy
        ld      a,(iy+0)
        add     a,a
        add     a,a
        add     a,a
        ld      l,a
        ld      h,0
        ld      de,actor_kinds
        add     hl,de
        ld      a,(hl)
        ld      (gk_mlift),a
        inc     hl
        inc     hl
        inc     hl
        ld      a,(hl)
        ld      (gk_mw),a
        inc     hl
        ld      a,(hl)
        ld      (gk_mh),a
        and     a
        ret
.none:  scf
        ret

op_push0:
        ld      hl,0
        jp      rc_pf
op_push1:
        ld      hl,1
        jp      rc_pf

; BLOCKED: the actor's box one pixel ahead is outside the room or in a wall.
op_blocked:
        call    ctx_actor
        jp      c,op_push0
        ld      a,(iy+9)
        call    act_probe_x
        jp      c,op_push1
        jp      op_push0

; NOFLOOR: under the front of the box, one pixel ahead, there is nothing to stand on.
op_nofloor:
        call    ctx_actor
        jp      c,op_push0
        ld      l,(iy+2)
        ld      h,0
        ld      a,(iy+9)
        bit     7,a
        jp      nz,.left
        inc     hl
        ld      a,(gk_mw)
        dec     a
        ld      e,a
        ld      d,0
        add     hl,de
        jp      .lead
.left:  dec     hl
.lead:  ld      a,h
        and     a
        jp      nz,op_push1
        ld      a,l
        rrca
        rrca
        rrca
        and     31
        ld      c,a
        ld      a,(iy+3)
        ld      hl,gk_mh
        add     a,(hl)
        jp      c,op_push1
        rrca
        rrca
        rrca
        and     31
        ld      b,a
        call    cell_flags
        and     F_BLOCK
        jp      z,op_push1
        jp      op_push0

; NEAR n: the player is within n pixels across and down.
op_near:
        ld      b,(ix+0)
        inc     ix
        call    ctx_actor
        jp      c,op_push0
        ld      a,(gk_x)
        sub     (iy+2)
        jp      nc,.ax
        neg
.ax:    cp      b
        jp      z,.y
        jp      nc,op_push0
.y:     ld      a,(gk_y)
        sub     (iy+3)
        jp      nc,.ay
        neg
.ay:    cp      b
        jp      z,op_push1
        jp      nc,op_push0
        jp      op_push1

; LEVEL: the player's box and the actor's overlap in height.
op_level:
        call    ctx_actor
        jp      c,op_push0
        ld      a,(iy+3)
        ld      hl,gk_mh
        add     a,(hl)
        jp      c,.c1
        ld      c,a
        ld      a,(gk_y)
        cp      c
        jp      nc,op_push0
.c1:    ld      a,(gk_y)
        add     a,16
        ld      c,a
        ld      a,(iy+3)
        cp      c
        jp      nc,op_push0
        jp      op_push1

op_turn:
        call    ctx_actor
        jp      c,rc_loop
        ld      a,(iy+9)
        neg
        ld      (iy+9),a
        jp      rc_loop

op_face:
        call    ctx_actor
        jp      c,rc_loop
        ld      a,(gk_x)
        cp      (iy+2)
        jp      z,rc_loop
        ld      a,1
        jp      nc,.set
        ld      a,$FF
.set:   ld      (iy+9),a
        jp      rc_loop

; MOVE by, mode: mode bits 0 to 2 the heading (0 forward, 1 towards, 2 away, 3 left, 4 right, 5 up, 6 down, 7 between
; its patrol points), bit 3 walking along a floor. `by` pixels, one at a time, until one is refused.
op_move:
        ld      a,(ix+0)
        ld      (gk_mby),a
        ld      a,(ix+1)
        ld      (gk_mmode),a
        inc     ix
        inc     ix
        call    ctx_actor
        jp      c,rc_loop
        ld      a,(gk_mmode)
        and     8
        ld      (gk_mfloor),a
.pix:   ld      a,(gk_mby)
        and     a
        jp      z,rc_loop
        dec     a
        ld      (gk_mby),a
        call    move_pixel
        jp      c,.pix
        jp      rc_loop

; One pixel of a move: carry if it was made (and the move goes on).
move_pixel:
        ld      a,(gk_mmode)
        and     7
        jp      z,.fwd
        cp      7
        jp      z,move_between
        cp      3
        jp      c,.toward               ; 1 and 2
        cp      5
        jp      nc,.vert                ; 5 and 6
        cp      3                       ; left, right
        ld      a,$FF
        jp      z,.lr
        ld      a,1
.lr:    ld      (iy+9),a
        jp      act_step_x
.vert:  cp      5
        ld      a,$FF
        jp      z,.ud
        ld      a,1
.ud:    jp      act_step_y
.fwd:   ld      a,(iy+9)
        call    act_step_x
        ret     c
        ld      a,(iy+9)                ; refused: it turns round
        neg
        ld      (iy+9),a
        and     a
        ret
.toward:
        ld      a,(iy+2)                ; the sign of the player's x - its x, and of y
        ld      c,a
        ld      a,(gk_x)
        call    sign_of
        ld      (gk_mdx),a
        ld      a,(iy+3)
        ld      c,a
        ld      a,(gk_y)
        call    sign_of
        ld      (gk_mdy),a
        ld      a,(gk_mmode)
        and     7
        cp      2
        jp      nz,.keep
        ld      a,(gk_mdx)
        neg
        ld      (gk_mdx),a
        ld      a,(gk_mdy)
        neg
        ld      (gk_mdy),a
.keep:  ld      a,(gk_mfloor)
        and     a
        jp      z,.free
        ld      a,(gk_mdx)              ; along the floor: x only
        and     a
        ret     z
        ld      (iy+9),a
        jp      act_step_x
.free:  xor     a
        ld      (gk_mmv),a
        ld      a,(gk_mdx)
        and     a
        jp      z,.fy
        ld      (iy+9),a
        call    act_step_x
        jp      nc,.fy
        ld      a,1
        ld      (gk_mmv),a
.fy:    ld      a,(gk_mdy)
        and     a
        jp      z,.fe
        call    act_step_y
        jp      nc,.fe
        ld      a,1
        ld      (gk_mmv),a
.fe:    ld      a,(gk_mmv)
        and     a
        ret     z
        scf
        ret

; A = the sign of (A - C): 0, 1 or $FF.
sign_of:
        cp      c
        ld      a,0
        ret     z
        ld      a,1
        ret     nc
        ld      a,$FF
        ret

; Between the patrol points: a pixel towards the one it is going to (x, then y); on arriving it turns round.
move_between:
        bit     7,(iy+8)
        jp      nz,.back
        ld      d,(iy+6)
        ld      e,(iy+7)
        jp      .go
.back:  ld      d,(iy+4)
        ld      e,(iy+5)
.go:    ld      a,d
        ld      (gk_mtx),a
        ld      a,e
        ld      (gk_mty),a
        ld      a,(iy+2)
        cp      d
        ld      c,0
        jp      z,.xs
        ld      c,1
        jp      c,.xs
        ld      c,$FF
.xs:    ld      a,c
        and     a
        jp      z,.ys
        ld      b,0
        call    act_shift
.ys:    ld      a,(gk_mty)
        ld      e,a
        ld      a,(iy+3)
        cp      e
        ld      b,0
        jp      z,.yv
        ld      b,1
        jp      c,.yv
        ld      b,$FF
.yv:    ld      a,b
        and     a
        jp      z,.chk
        ld      c,0
        call    act_shift
.chk:   ld      a,(gk_mtx)
        cp      (iy+2)
        jp      nz,.more
        ld      a,(gk_mty)
        cp      (iy+3)
        jp      nz,.more
        ld      a,(iy+8)
        neg
        ld      (iy+8),a
        and     a
        ret
.more:  scf
        ret

; The box of the actor at IY moved one pixel along x (A = 1 or $FF): D = its new x, E = the pixel column of its
; leading edge. Carry: that is outside the room or in a wall.
act_probe_x:
        ld      c,a
        ld      a,(iy+2)
        bit     7,c
        jp      nz,.left
        inc     a
        jp      z,.out
        ld      d,a
        ld      hl,gk_mw
        add     a,(hl)
        jp      nc,.rin
        and     a
        jp      nz,.out
.rin:   dec     a
        ld      e,a
        jp      .chk
.left:  and     a
        jp      z,.out
        dec     a
        ld      d,a
        ld      e,a
.chk:   push    de
        ld      e,(iy+3)
        ld      a,(gk_mw)
        dec     a
        ld      b,a
        ld      a,(gk_mh)
        dec     a
        ld      c,a
        call    box_solid
        pop     de
        ret
.out:   scf
        ret

; One pixel sideways for the actor at IY (A = 1 or $FF), walking if gk_mfloor: carry if it moved.
act_step_x:
        ld      (gk_mdir),a
        call    act_probe_x
        jp      c,.fail
        ld      a,(gk_mfloor)
        and     a
        jp      z,.go
        push    de
        ld      a,(iy+3)
        ld      hl,gk_mh
        add     a,(hl)
        jp      c,.nofloor
        rrca
        rrca
        rrca
        and     31
        ld      b,a
        ld      a,e
        rrca
        rrca
        rrca
        and     31
        ld      c,a
        call    cell_flags
        and     F_BLOCK
        pop     de
        jp      z,.fail
.go:    ld      a,(gk_mdir)
        ld      c,a
        ld      b,0
        call    act_shift
        scf
        ret
.nofloor:
        pop     de
.fail:  and     a
        ret

; One pixel up or down for the actor at IY (A = 1 or $FF): carry if it moved.
act_step_y:
        ld      (gk_mdir),a
        ld      c,a
        ld      a,(iy+3)
        bit     7,c
        jp      nz,.up
        inc     a
        jp      z,.fail
        ld      e,a
        ld      hl,gk_mh
        add     a,(hl)
        jp      c,.fail
        cp      161
        jp      nc,.fail
        jp      .chk
.up:    and     a
        jp      z,.fail
        dec     a
        ld      e,a
.chk:   ld      d,(iy+2)
        ld      a,(gk_mw)
        dec     a
        ld      b,a
        ld      a,(gk_mh)
        dec     a
        ld      c,a
        call    box_solid
        jp      c,.fail
        ld      a,(gk_mdir)
        ld      b,a
        ld      c,0
        call    act_shift
        scf
        ret
.fail:  and     a
        ret

; Moves the actor at IY by C along x and B along y (0, 1 or $FF). A lift takes the player along if it is standing on
; it (sideways, a wall leaves it behind; up or down, no room crushes it), and pushes a player that it moves into.
act_shift:
        ld      a,(gk_mlift)
        and     a
        jp      nz,.lift
        ld      a,(iy+2)
        add     a,c
        ld      (iy+2),a
        ld      a,(iy+3)
        add     a,b
        ld      (iy+3),a
        ret
.lift:  push    bc
        call    lift_rides
        sbc     a,a
        and     1
        ld      (gk_mride),a
        call    lift_overlap
        sbc     a,a
        and     1
        ld      (gk_mwas),a
        pop     bc
        ld      a,(iy+2)
        add     a,c
        ld      (iy+2),a
        ld      a,(iy+3)
        add     a,b
        ld      (iy+3),a
        ld      a,(gk_mride)
        and     a
        jp      z,.not
        ld      a,c
        and     a
        jp      z,.vert
        jp      shove_x                 ; carried sideways as far as it is free
.vert:  ld      a,b
        call    shove_y
        ret     c
        jp      .die
.not:   ld      a,(gk_mwas)
        and     a
        ret     nz
        push    bc
        call    lift_overlap
        pop     bc
        ret     nc
        ld      a,c
        and     a
        jp      z,.pv
        call    shove_x
        ret     c
        jp      .die
.pv:    ld      a,b
        call    shove_y
        ret     c
.die:   ld      hl,gk_pend
        set     0,(hl)
        ret

; The player's box moved one pixel for a lift (A = 1 or $FF): carry if it was free to.
shove_x:
        ld      c,a
        ld      a,(gk_x)
        bit     7,c
        jp      nz,.l
        cp      248
        jp      nc,.no
        inc     a
        jp      .t
.l:     and     a
        jp      z,.no
        dec     a
.t:     ld      d,a
        ld      a,(gk_y)
        ld      e,a
        ld      bc,7*256+15
        call    box_solid
        jp      c,.no
        ld      a,d
        ld      (gk_x),a
        scf
        ret
.no:    and     a
        ret

shove_y:
        ld      c,a
        ld      a,(gk_y)
        bit     7,c
        jp      nz,.u
        cp      144
        jp      nc,.no
        inc     a
        jp      .t
.u:     and     a
        jp      z,.no
        dec     a
.t:     ld      e,a
        ld      a,(gk_x)
        ld      d,a
        ld      bc,7*256+15
        call    box_solid
        jp      c,.no
        ld      a,e
        ld      (gk_y),a
        scf
        ret
.no:    and     a
        ret

; Carry: the player is standing on the lift at IY (on the ground, its feet at the lift's top, over some of it).
lift_rides:
        ld      a,(gk_mode)
        and     a
        jp      nz,.no
        ld      a,(gk_y)
        add     a,16
        cp      (iy+3)
        jp      nz,.no
        jp      player_x_overlap
.no:    and     a
        ret

; Carry: the player's box and the box of the actor at IY overlap across.
player_x_overlap:
        ld      a,(iy+2)
        ld      hl,gk_mw
        add     a,(hl)
        jp      c,.c1
        ld      c,a
        ld      a,(gk_x)
        cp      c
        jp      nc,.no
.c1:    ld      a,(gk_x)
        add     a,8
        ld      c,a
        ld      a,(iy+2)
        cp      c
        jp      nc,.no
        scf
        ret
.no:    and     a
        ret

; Carry: the two boxes overlap.
lift_overlap:
        call    player_x_overlap
        ret     nc
        ld      a,(iy+3)
        ld      hl,gk_mh
        add     a,(hl)
        jp      c,.c1
        ld      c,a
        ld      a,(gk_y)
        cp      c
        jp      nc,.no
.c1:    ld      a,(gk_y)
        add     a,16
        ld      c,a
        ld      a,(iy+3)
        cp      c
        jp      nc,.no
        scf
        ret
.no:    and     a
        ret

; The code of each opcode (section 4 of GAMEKIT-BYTECODE.md), $00 to $53; what isn't one ends the rule.
rc_table:
        dw      rc_end,op_push8,op_push16,op_var,op_abil,op_room,op_pstate,op_exit          ; 00 to 07
        dw      op_rnd,op_blocked,op_nofloor,op_near,op_level,rc_end,rc_end,rc_end          ; 08 to 0F
        dw      op_eq,op_ne,op_lt,op_le,op_gt,op_ge,rc_end,rc_end                           ; 10 to 17
        dw      op_add,op_sub,rc_end,rc_end,rc_end,rc_end,rc_end,rc_end                     ; 18 to 1F
        dw      op_req,rc_end,rc_end,rc_end,rc_end,rc_end,rc_end,rc_end                     ; 20 to 27
        dw      rc_end,rc_end,rc_end,rc_end,rc_end,rc_end,rc_end,rc_end                     ; 28 to 2F
        dw      op_setv,op_seta,op_timeda,op_state,op_exitopen,op_exitshut,op_doors,op_tile ; 30 to 37
        dw      op_tileat,op_collect,op_remove,op_actor,op_teleport,op_move,op_turn,op_face ; 38 to 3F
        dw      op_sound,op_music,op_msg,op_border,op_tstart,op_tstop,rc_end,rc_end         ; 40 to 47
        dw      rc_end,rc_end,rc_end,rc_end,rc_end,rc_end,rc_end,rc_end                     ; 48 to 4F
        dw      op_die,op_done,op_win,op_lose                                               ; 50 to 53

; A = an actor's number: HL = its record.
actor_addr:
        ld      l,a
        ld      h,0
        add     hl,hl
        add     hl,hl
        ld      e,l
        ld      d,h
        add     hl,hl
        add     hl,de
        ld      de,gk_actors
        add     hl,de
        ret

; ============================================================================================================
; The variables: set within 0 to their maximum, and the change raised as an event as the reference does.
; ============================================================================================================

; A = variable (0 to 15), HL = its new value: kept to the variable's maximum.
setvar:
        add     a,a
        ld      c,a
        ld      b,0
        push    bc
        ex      de,hl                   ; DE = the value
        ld      hl,var_max
        add     hl,bc
        ld      a,(hl)
        inc     hl
        ld      h,(hl)
        ld      l,a                     ; HL = the maximum
        push    hl
        and     a
        sbc     hl,de
        pop     hl
        jr      nc,.fits                ; value <= maximum
        ex      de,hl                   ; DE = the maximum
.fits:  ld      hl,gk_score
        add     hl,bc
        ld      c,(hl)
        inc     hl
        ld      b,(hl)                  ; BC = the old value
        ld      (hl),d
        dec     hl
        ld      (hl),e
        pop     hl                      ; the variable's number, twice
        ld      a,b
        cp      d
        jr      nz,.changed
        ld      a,c
        cp      e
        ret     z
.changed:
        ld      a,l
        srl     a
        jp      raise_cross

; ============================================================================================================
; Entering a room (section 9): A = the room. Placed at gk_px, gk_py if gk_place is 1, else at its start.
; ============================================================================================================
enter_room:
        ld      (gk_room),a
        add     a,a
        ld      l,a
        ld      h,0
        ld      de,room_table
        add     hl,de
        ld      a,(hl)
        inc     hl
        ld      h,(hl)
        ld      l,a
        ld      (gk_rp),hl
        push    hl
        pop     ix
        push    hl
        ld      de,2
        add     hl,de
        ld      de,gk_exits
        ld      bc,5
        ldir
        pop     hl
        ld      l,(ix+8)                ; the cells, run-length coded: (count, kind) pairs
        ld      h,(ix+9)
        ld      de,map
.run:   ld      b,(hl)
        inc     hl
        ld      a,(hl)
        inc     hl
.fill:  ld      (de),a
        inc     de
        djnz    .fill
        ld      a,d
        cp      MAP_HI+2
        jr      c,.run
        ld      a,e
        cp      128
        jr      c,.run
        ld      de,map                  ; the pickups
        ld      bc,0
.cnt:   ld      a,(de)
        ld      l,a
        ld      h,KT_HI
        bit     4,(hl)
        jr      z,.np
        inc     bc
.np:    inc     de
        ld      a,d
        cp      MAP_HI+2
        jr      c,.cnt
        ld      a,e
        cp      128
        jr      c,.cnt
        ld      (gk_pickups),bc
        ld      hl,gk_actors            ; the actors
        ld      de,gk_actors+1
        ld      bc,MAX_ACTORS*ACT_SIZE-1
        ld      (hl),0
        ldir
        ld      a,(ix+7)
        ld      (gk_nact),a
        inc     a
        ld      (sprite_count),a
        push    ix
        pop     hl
        ld      de,12
        add     hl,de
        ld      iy,gk_actors
        ld      a,(gk_nact)
        and     a
        jr      z,.noact
        ld      b,a
.mk:    ld      a,(hl)
        inc     hl
        ld      (iy+0),a
        ld      (iy+1),1
        ld      a,(hl)
        inc     hl
        ld      (iy+2),a
        ld      (iy+4),a
        ld      a,(hl)
        inc     hl
        ld      (iy+3),a
        ld      (iy+5),a
        ld      a,(hl)
        inc     hl
        ld      (iy+6),a
        ld      a,(hl)
        inc     hl
        ld      (iy+7),a
        ld      (iy+8),1
        ld      a,(iy+6)                ; it faces the way its other end lies
        cp      (iy+2)
        ld      a,1
        jr      nc,.faced
        ld      a,$FF
.faced: ld      (iy+9),a
        ld      de,ACT_SIZE
        add     iy,de
        djnz    .mk
.noact: xor     a                       ; no actor sprite shows until the sync
        ld      hl,sprites+SPR_SIZE
        ld      de,SPR_SIZE
        ld      b,MAX_ACTORS
.sp:    ld      (hl),a
        add     hl,de
        djnz    .sp
        ld      a,(gk_place)
        and     a
        jr      nz,.placed
        ld      a,(ix+0)
        ld      (gk_x),a
        ld      a,(ix+1)
        ld      (gk_y),a
        jr      .set
.placed:
        ld      a,(gk_px)
        ld      (gk_x),a
        ld      a,(gk_py)
        ld      (gk_y),a
.set:   xor     a
        ld      (gk_place),a
        ld      (gk_mode),a
        ld      (gk_ji),a
        ld      (gk_adir),a
        ld      (gk_slide),a
        ld      (gk_exit_open),a
        ld      (gk_ncrum),a
        ld      (gk_qh),a
        ld      (gk_qc),a
        dec     a
        ld      (gk_exit_side),a
        ld      l,(ix+10)
        ld      h,(ix+11)
        ld      (room_name_ptr),hl
        ld      a,1
        ld      (cell_overflow),a       ; the whole room is drawn at the next render
        call    status_draw
        ld      a,EVN_ROOM
        call    raise0
        ld      hl,(gk_pickups)
        ld      a,h
        or      l
        jr      nz,.some
        ld      a,EVN_ALLPICK
        call    raise0
.some:  jp      drain

; Leaving by the edge the player's moves chose (section 6, step 4).
leave_room:
        ld      a,(gk_exit_side)
        ld      c,a
        ld      a,$FF
        ld      (gk_exit_side),a
        ld      b,0
        ld      hl,gk_exits
        add     hl,bc
        ld      a,(hl)
        ld      (gk_s4),a               ; the room it leads to
        ld      hl,(gk_x)               ; L = x, H = y
        ld      a,c
        and     a
        jr      z,.left
        dec     a
        jr      z,.right
        dec     a
        jr      z,.up
        ld      h,0
        jr      .go
.left:  ld      l,248
        jr      .go
.right: ld      l,0
        jr      .go
.up:    ld      h,144
.go:    ld      (gk_px),hl
        ld      a,1
        ld      (gk_place),a
        ld      a,(gk_s4)
        jp      enter_room

; ============================================================================================================
; Outcomes (section 6, step 8): a death or a completed room, up to four times.
; ============================================================================================================
outcomes:
        ld      b,4
.loop:  push    bc
        call    outcome_once
        pop     bc
        ret     nc
        djnz    .loop
        ret

; Carry if something was done and there may be more.
outcome_once:
        ld hl,gk_pend
        bit     2,(hl)
        jr      z,.nowin
        res     2,(hl)
        ld      a,PH_WON
        ld      (gk_phase),a
        ld      hl,txt_won
        call    show_text
.nowin: ld      hl,gk_pend
        bit     3,(hl)
        jr      z,.nolose
        res     3,(hl)
        ld      a,PH_OVER
        ld      (gk_phase),a
        ld      hl,txt_over
        call    show_text
.nolose:
        ld      a,(gk_phase)
        and     a
        jr      z,.playing
        ld      hl,gk_pend              ; the game is over or the player dying: what was pending is dropped
        ld      (hl),0
        and     a
        ret
.playing:
        ld      a,(gk_pend)
        bit     0,a
        jr      z,.nodeath
        and     $EC                     ; a death drops the rest that was pending
        ld      (gk_pend),a
        ld      a,PH_DYING
        ld      (gk_phase),a
        ld      a,50
        ld      (gk_dying),a
        ld      hl,(gk_lives)
        ld      a,h
        or      l
        jr      z,.nolife
        dec     hl
        ld      a,VAR_LIVES
        call    setvar
.nolife:
        ld      a,SND_DIE
        call    play_effect
        ld      a,EVN_DIED
        call    raise0
        call    drain
        scf
        ret
.nodeath:
        bit     1,a
        jr      nz,.done
        bit     4,a
        jr      nz,.tele
        and     a
        ret
.tele:  res     4,a
        ld      (gk_pend),a
        ld      a,1
        ld      (gk_place),a
        ld      a,(gk_tele+1)
        ld      (gk_px),a
        ld      a,(gk_tele+2)
        ld      (gk_py),a
        ld      a,(gk_tele)
        call    enter_room
        scf
        ret
.done:  res     1,a
        ld      (gk_pend),a
        ld      a,EVN_COMPLETE
        call    raise0
        call    drain
        ld      a,(gk_next)
        inc     a
        jr      z,.win
        dec     a
        ld      c,a
        xor     a
        ld      (gk_place),a
        ld      a,c
        call    enter_room
        scf
        ret
.win:   ld      a,PH_WON
        ld      (gk_phase),a
        ld      hl,txt_won
        call    show_text
        scf
        ret

; ============================================================================================================
; The player (section 5).
; ============================================================================================================

; One pixel sideways: A = 1 or $FF. Carry if it moved.
move_x:
        ld      c,a
        ld      a,(gk_x)
        ld      d,a
        bit     7,c
        jr      nz,.left
        cp      248
        jr      nc,.edge1
        inc     d
        jr      .try
.left:  and     a
        jr      z,.edge0
        dec     d
.try:   ld      a,(gk_y)
        ld      e,a
        ld      bc,7*256+15
        call    box_solid
        jr      c,.blocked
        ld      a,d
        ld      (gk_x),a
        scf
        ret
.blocked:
        call    push_doors
        and     a
        ret
.edge0: xor     a
        jr      .edge
.edge1: ld      a,1
.edge:  call    leave_side
        and     a
        ret

; The room's edge A (0 left, 1 right, 2 up, 3 down) is the way out, if a room is joined there and no other way was chosen.
leave_side:
        ld      c,a
        ld      b,0
        ld      hl,gk_exits
        add     hl,bc
        ld      a,(hl)
        inc     a
        ret     z
        ld      a,(gk_exit_side)
        inc     a
        ret     nz
        ld      a,c
        ld      (gk_exit_side),a
        ret

; A door pushed against opens, using a key: the box at D = x, E = y.
push_doors:
        ld      bc,7*256+15
        call    box_cells
        xor     a
        ld      (gk_s0),a
        ld      (gk_s1),a
        call    door_loop
        ld      a,(gk_s0)
        and     a
        ret     z
        ld      hl,(gk_keys)
        ld      a,h
        or      l
        ret     z
        dec     hl
        ld      a,VAR_KEYS
        call    setvar                  ; one key less (a change like any: rules may answer it)
        ld      a,1
        ld      (gk_s1),a
door_loop:
        ld      a,(gk_r0)
        ld      b,a
.row:   ld      a,(gk_c0)
        ld      c,a
.col:   push    bc
        call    cell_flags
        and     F_SOLID+F_DOOR
        cp      F_SOLID+F_DOOR
        jr      nz,.skip
        ld      a,(gk_s1)
        and     a
        jr      nz,.open
        inc     a
        ld      (gk_s0),a
        jr      .skip
.open:  pop     bc
        push    bc
        xor     a
        call    set_cell
.skip:  pop     bc
        ld      a,(gk_c1)
        cp      c
        jr      z,.next
        inc     c
        jr      .col
.next:  ld      a,(gk_r1)
        cp      b
        ret     z
        inc     b
        jr      .row

; One pixel up or down: A = 1 or $FF, B = 1 if free (flying, climbing). Carry if it moved.
move_y:
        ld      c,a
        ld      a,(gk_y)
        bit     7,c
        jr      nz,.up
        cp      144
        jr      nc,.bottom
        inc     a
        ld      (gk_ny),a
        ld      a,b
        and     a
        jr      nz,.solid
        call    grounded_player
        jr      c,.refuse
.solid: ld      a,(gk_x)
        ld      d,a
        ld      a,(gk_ny)
        ld      e,a
        ld      bc,7*256+15
        call    box_solid
        jr      c,.refuse
        ld      a,(gk_ny)
        ld      (gk_y),a
        scf
        ret
.up:    and     a
        jr      z,.top
        dec     a
        ld      (gk_ny),a
        jr      .solid
.top:   ld      a,2
        call    leave_side
        jr      .refuse
.bottom:
        ld      a,(gk_exits+3)
        inc     a
        jr      z,.fell
        ld      a,3
        call    leave_side
        jr      .refuse
.fell:  ld      a,EVN_FELL
        call    raise0
        ld      a,144
        ld      (gk_y),a
.refuse:
        and     a
        ret

; walk times move_x: A = the direction (0, 1 or $FF).
walk_x:
        and     a
        ret     z
        ld      (gk_s6),a
        ld      a,(gk_ab_walk)
        and     a
        ret     z
        ld      b,a
.l:     push    bc
        ld      a,(gk_s6)
        call    move_x
        pop     bc
        djnz    .l
        ret

; The direction the player has in the air: steered, or the one it left the ground with.
air_dir:
        ld      a,(moves+MV_STEER)
        and     a
        ld      a,(gk_dir)
        ret     nz
        ld      a,(gk_adir)
        ret

; A = nonzero for the cell the box's top reaches, else the one its feet reach: carry if it is a ladder.
ladder_ok:
        ld      b,a
        ld      a,(gk_y)
        inc     b
        dec     b
        jr      z,.down
        add     a,15
        jr      .row
.down:  add     a,16
.row:   rrca
        rrca
        rrca
        and     31
        ld      b,a
        ld      a,(gk_x)
        add     a,4
        rrca
        rrca
        rrca
        and     31
        ld      c,a
        call    cell_flags
        and     F_CLIMB
        ret     z
        scf
        ret

; Takes hold of a ladder at the middle: carry if the player did.
try_grab:
        ld      a,(gk_in)
        and     KEY_UP
        call    ladder_ok
        ret     nc
        ld      a,(gk_x)
        add     a,4
        and     $F8
        ld      d,a
        ld      hl,gk_x
        cp      (hl)
        jr      z,.set
        ld      a,(gk_y)
        ld      e,a
        ld      bc,7*256+15
        call    box_solid
        jr      c,.fail
.set:   ld      a,d
        ld      (gk_x),a
        scf
        ret
.fail:  and     a
        ret

start_jump:
        ld      a,MODE_JUMP
        ld      (gk_mode),a
        xor     a
        ld      (gk_ji),a
        ld      a,(gk_dir)
        ld      (gk_adir),a
        ld      a,(gk_y)
        ld      (gk_ffrom),a
        ld      a,(gk_ab_dj)
        ld      (gk_jleft),a
        ld      a,SND_JUMP
        call    play_effect
        ld      a,EVN_JUMPED
        jp      raise_keep

start_fall:
        ld      a,MODE_FALL
        ld      (gk_mode),a
        ld      a,(gk_y)
        ld      (gk_ffrom),a
        xor     a
        ld      (gk_adir),a
        ret

; A landing.
land:   xor     a
        ld      (gk_mode),a
        ld      (gk_adir),a
        ld      a,(gk_ab_dj)
        ld      (gk_jleft),a
        ld      a,EVN_LANDED
        call    raise0
        ld      a,(gk_y)
        ld      hl,gk_ffrom
        sub     (hl)
        ret     c
        ld      hl,moves+MV_MAXFALL
        cp      (hl)
        ret     z
        ret     c
        ld      a,EVN_FELL
        jp      raise0

player_tick:
        ld      a,(gk_in)
        ld      c,a
        xor     a
        bit     1,c
        jr      z,.nr
        inc     a
.nr:    bit     0,c
        jr      z,.nl
        dec     a
.nl:    ld      (gk_dir),a
        and     a
        jr      z,.nf
        ld      (gk_face),a
.nf:    ld      a,(gk_ab_fly)           ; 1 flying starts and stops
        and     a
        jr      z,.nofly
        ld      a,MODE_FLY
        ld      (gk_mode),a
        jr    .flyset
.nofly: ld      a,(gk_mode)
        cp      MODE_FLY
        jr      nz,.flyset
        call    start_fall
.flyset:
        ld      a,(gk_in)               ; 2 a jump in the air
        and     KEY_JUMP
        jr      z,.nopress
        ld      a,(gk_prev)
        and     KEY_JUMP
        jr      nz,.nopress
        ld      a,(gk_mode)
        cp      MODE_JUMP
        jr      z,.dj
        cp      MODE_FALL
        jr      nz,.nopress
.dj:    ld      a,(gk_jleft)
        and     a
        jr      z,.nopress
        dec     a
        ld      (gk_jleft),a
        ld      a,MODE_JUMP
        ld      (gk_mode),a
        xor     a
        ld      (gk_ji),a
        ld      a,(moves+MV_STEER)
        and     a
        jr      z,.nosteer
        ld      a,(gk_dir)
        ld      (gk_adir),a
.nosteer:
        ld      a,SND_JUMP
        call    play_effect
        ld      a,EVN_JUMPED
        call    raise_keep
.nopress:
        ld      a,(gk_mode)             ; 3 on the ground
        and     a
        jr      nz,.bymode
        call    grounded_player
        jr      c,.stand
        call    start_fall
        jr      .bymode
.stand: ld      a,(gk_in)
        and     KEY_JUMP
        jr      z,.nojump
        call    start_jump
        jr      .bymode
.nojump:
        ld      a,(gk_ab_climb)
        and     a
        jr      z,.bymode
        ld      a,(gk_in)
        and     KEY_UP+KEY_DOWN
        jr      z,.bymode
        call    try_grab
        jr      nc,.bymode
        ld      a,MODE_CLIMB
        ld      (gk_mode),a
.bymode:
        ld      a,(gk_mode)             ; 4 by mode
        and     a
        jr      z,.ground
        dec     a
        jr      z,.jump
        dec     a
        jr      z,.fall
        dec     a
        jr      z,.climb
        call    mode_fly
        jr      .crumble
.ground:
        call    walk_ground
        jr      .crumble
.jump:  call    mode_jump
        jr      .crumble
.fall:  call    mode_fall
        jr      .crumble
.climb: call    mode_climb
.crumble:
        ld      a,(gk_mode)             ; 5 crumbling floors
        and     a
        jr      z,.cr
        cp      MODE_CLIMB
        ret     nz
.cr:    call    cell_grounded_player
        ret     nc
        jp      crumble

; The ground: sliding on ice, walking, the conveyor under the feet.
walk_ground:
        ld      a,(gk_y)
        add     a,16
        rrca
        rrca
        rrca
        and     31
        ld      (gk_wrow),a
        ld      a,(gk_x)
        rrca
        rrca
        rrca
        and     31
        ld      (gk_wc0),a
        ld      a,(gk_x)
        add     a,7
        rrca
        rrca
        rrca
        and     31
        ld      (gk_wc1),a
        xor     a
        ld      (gk_wmask),a
        ld      (gk_wice),a
        ld      a,(has_lifts)           ; on a lift and not on a cell, nothing under the feet is a cell
        and     a
        jr      z,.scan
        call    cell_grounded_player
        jr      nc,.one
.scan:  ld      a,(gk_wrow)
        ld      b,a
        ld      a,(gk_wc0)
        ld      c,a
        ld      e,1
        call    under_one
        ld      a,(gk_wc1)
        ld      hl,gk_wc0
        cp      (hl)
        jr      z,.one
        ld      c,a
        ld      a,(gk_wrow)
        ld      b,a
        ld      e,2
        call    under_one
.one:   ld      a,(gk_wice)
        and     a
        jr      z,.noice
        ld      a,(gk_dir)
        and     a
        jr      z,.usesl
        ld      (gk_slide),a
        jr      .have
.usesl: ld      a,(gk_slide)
        jr      .have
.noice: xor     a
        ld      (gk_slide),a
        ld      a,(gk_dir)
.have:  ld      (gk_s7),a
        and     a
        jr      z,.belt
        ld      a,(gk_ab_walk)
        and     a
        jr      z,.belt
        ld      b,a
.wl:    push    bc
        ld      a,(gk_s7)
        call    move_x
        pop     bc
        jr      c,.moved
        xor     a
        ld      (gk_slide),a
.moved: djnz    .wl
.belt:  ld      a,(gk_wmask)            ; the first cell under the player (leftmost) with a conveyor
        and     1
        jr      z,.b1
        ld      a,(gk_wrow)
        ld      b,a
        ld      a,(gk_wc0)
        ld      c,a
        call    conv_of
        and     a
        jr      nz,.belt_on
.b1:    ld      a,(gk_wmask)
        and     2
        ret     z
        ld      a,(gk_wrow)
        ld      b,a
        ld      a,(gk_wc1)
        ld      c,a
        call    conv_of
        and     a
        ret     z
.belt_on:
        ld      b,a
        ld      c,1
        bit     7,a
        jr      z,.bl
        neg
        ld      b,a
        ld      c,$FF
.bl:    push    bc
        ld      a,c
        call    move_x
        pop     bc
        djnz    .bl
        ret

; E = the bit for this cell: it is part of what is under the player if it supports, and slippery if it is.
under_one:
        call    supports_cell
        ret     nc
        ld      a,(gk_wmask)
        or      e
        ld      (gk_wmask),a
        call    cell_flags
        and     F_SLIP
        ret     z
        ld      (gk_wice),a
        ret

; The conveyor speed of the kind in a cell (signed).
conv_of:
        call    kind_at
        or      128
        ld      l,a
        ld      h,KT_HI
        ld      a,(hl)
        ret

; The jump table's number for this tick: the rising part scaled by the jump height, slow fall's limit.
jump_dy:
        ld      a,(moves+MV_JLEN)
        ld      c,a
        ld      a,(gk_ji)
        cp      c
        jr      c,.in
        ld      a,c
        dec     a
.in:    ld      e,a
        ld      d,0
        ld      hl,jump_table
        add     hl,de
        ld      a,(hl)
        bit     7,a
        jr      z,.slow
        ld      c,a
        ld      a,(gk_ab_jh)
        cp      100
        ld      a,c
        jr      z,.slow
        neg                             ; the rising number times the percent, over 100, towards 0
        ld      b,a
        ld      hl,0
        ld      a,(gk_ab_jh)
        ld      e,a
        ld      d,0
        inc     b
        dec     b
        jr      z,.q
.mul:   add     hl,de
        djnz    .mul
.q:     ld      c,0
        ld      de,100
.div:   and     a
        sbc     hl,de
        jr      c,.divd
        inc     c
        jr      .div
.divd:  ld      a,c
        cp      128
        jr      c,.neg
        ld      a,127
.neg:   neg
.slow:  ld      c,a
        ld      a,(gk_ab_slow)
        and     a
        ld      a,c
        ret     z
        bit     7,a
        ret     nz
        ld      c,a
        ld      a,(gk_ab_slow)
        cp      c
        ld      a,c
        ret     nc
        ld      a,(gk_ab_slow)
        ret

; The first entry of the jump table that is 0 or more (its length if none).
apex:   ld      hl,jump_table
        ld      a,(moves+MV_JLEN)
        ld      b,a
        ld      c,0
.l:     bit     7,(hl)
        jr      z,.found
        inc     hl
        inc     c
        djnz    .l
.found: ld      a,c
        ret

mode_jump:
        call    air_dir
        call    walk_x
        call    jump_dy
        ld      (gk_dy),a
        ld      hl,gk_ji
        ld      a,(hl)
        inc     a
        jr      z,.sat
        ld      (hl),a
.sat:   xor     a
        ld      (gk_landed),a
        ld      a,(gk_dy)
        and     a
        jr      z,.moved
        ld      b,a
        ld      c,1
        bit     7,a
        jr      z,.mv
        neg
        ld      b,a
        ld      c,$FF
.mv:    push    bc
        ld      a,c
        ld      b,0
        call    move_y
        pop     bc
        jr      c,.ok
        ld      a,(gk_dy)
        bit     7,a
        jr      z,.land
        call    apex
        ld      (gk_ji),a
        jr      .moved
.land:  ld      a,1
        ld      (gk_landed),a
        jr      .moved
.ok:    djnz    .mv
.moved: ld      a,(moves+MV_FTOP)
        and     a
        jr      z,.chk
        ld      a,(gk_dy)
        bit     7,a
        jr      nz,.setff
        and     a
        jr      nz,.chk
.setff: ld      a,(gk_y)
        ld      (gk_ffrom),a
.chk:   ld      a,(gk_landed)
        and     a
        jp      nz,land
        ld      a,(gk_dy)
        bit     7,a
        ret     nz
        call    grounded_player
        ret     nc
        jp      land

mode_fall:
        call    air_dir
        call    walk_x
        ld      a,(moves+MV_FALL)
        ld      b,a
        ld      a,(gk_ab_slow)
        and     a
        jr      z,.speed
        cp      b
        jr      nc,.speed
        ld      b,a
.speed: xor     a
        ld      (gk_landed),a
        inc     b
        dec     b
        jr      z,.after
.f:     push    bc
        ld      a,1
        ld      b,0
        call    move_y
        pop     bc
        jr      c,.ok
        ld      a,1
        ld      (gk_landed),a
        jr      .after
.ok:    djnz    .f
.after: ld      a,(gk_landed)
        and     a
        jp      nz,land
        call    grounded_player
        ret     nc
        jp      land

mode_climb:
        ld      a,1
        call    ladder_ok
        ld      a,0
        rla
        ld      c,a
        push    bc
        xor     a
        call    ladder_ok
        ld      a,0
        rla
        pop     bc
        or      c
        ld      (gk_s0),a               ; on a ladder
        call    grounded_player
        ld      a,0
        rla
        ld      (gk_s1),a               ; standing
        ld      a,(gk_in)
        and     KEY_JUMP
        jr      nz,.end
        ld      a,(gk_s0)
        and     a
        jr      z,.end
        ld      a,(gk_dir)
        and     a
        jr      z,.move
        ld      a,(gk_s1)
        and     a
        jr      z,.move
.end:   ld      a,(gk_in)
        and     KEY_JUMP
        jr      z,.nj
        ld      a,(gk_s0)
        and     a
        jr      z,.nj
        jp      start_jump
.nj:    ld      a,(gk_s1)
        and     a
        jr      z,.fall
        xor     a
        ld      (gk_mode),a
        ret
.fall:  jp      start_fall
.move:  ld      a,(gk_in)
        ld      c,a
        xor     a
        bit     3,c
        jr      z,.nd
        inc     a
.nd:    bit     2,c
        jr      z,.nu
        dec     a
.nu:    and     a
        ret     z
        ld      (gk_s2),a
        ld      a,(moves+MV_CSPEED)
        and     a
        ret     z
        ld      b,a
.cl:    push    bc
        ld      a,(gk_s2)
        bit     7,a
        jr      nz,.up
        xor     a
        call    ladder_ok
        jr      nc,.nx
        ld      a,1
        ld      b,1
        call    move_y
        jr      .nx
.up:    ld      a,1
        call    ladder_ok
        jr      nc,.nx
        ld      a,$FF
        ld      b,1
        call    move_y
.nx:    pop     bc
        djnz    .cl
        ret

mode_fly:
        ld      a,(gk_ab_fly)
        ld      b,a
.l:     push    bc
        ld      a,(gk_dir)
        and     a
        call    nz,move_x
        ld      a,(gk_in)
        ld      c,a
        xor     a
        bit     3,c
        jr      z,.nd
        inc     a
.nd:    bit     2,c
        jr      z,.nu
        dec     a
.nu:    and     a
        jr      z,.n
        ld      b,1
        call    move_y
.n:     pop     bc
        djnz    .l
        ret

; Crumbling floors under the player: each supporting cell under the box counts a tick, and gives way at its limit.
crumble:
        ld      a,(gk_y)
        add     a,16
        rrca
        rrca
        rrca
        and     31
        ld      b,a
        ld      a,(gk_x)
        add     a,7
        rrca
        rrca
        rrca
        and     31
        ld      (gk_s1),a
        ld      a,(gk_x)
        rrca
        rrca
        rrca
        and     31
        ld      c,a
.col:   push    bc
        call    supports_cell
        jr      nc,.skip
        call    crumble_one
.skip:  pop     bc
        ld      a,(gk_s1)
        cp      c
        ret     z
        inc     c
        jr      .col

crumble_one:
        call    kind_at
        or      192
        ld      l,a
        ld      h,KT_HI
        ld      a,(hl)
        and     a
        ret     z
        ld      (gk_s2),a               ; the limit
        ld      a,b
        and     7
        rrca
        rrca
        rrca
        or      c
        ld      e,a
        ld      a,b
        rrca
        rrca
        rrca
        and     3
        ld      d,a                     ; DE = the cell's index
        push    bc
        ld      a,(gk_ncrum)
        ld      b,a
        ld      hl,gk_crum
        and     a
        jr      z,.add
.find:  ld      a,(hl)
        inc     hl
        cp      e
        jr      nz,.nx
        ld      a,(hl)
        cp      d
        jr      z,.found
.nx:    inc     hl
        inc     hl
        djnz    .find
.add:   ld      a,(gk_ncrum)
        cp      32
        jr      nc,.out
        inc     a
        ld      (gk_ncrum),a
        ld      (hl),e
        inc     hl
        ld      (hl),d
        inc     hl
        ld      (hl),0
        dec     hl
.found: inc     hl
        inc     (hl)
        ld      a,(gk_s2)
        cp      (hl)
        jr      z,.expire
        jr      nc,.out
.expire:
        dec     hl
        dec     hl
        ld      a,(gk_ncrum)
        dec     a
        ld      (gk_ncrum),a
        ld      e,a
        add     a,a
        add     a,e
        ld      e,a
        ld      d,0
        push    hl
        ld      hl,gk_crum
        add     hl,de
        pop     de
        ld      bc,3
        ldir
        pop     bc
        xor     a
        jp      set_cell
.out:   pop     bc
        ret

; ============================================================================================================
; What the player's box touches (section 6, step 5).
; ============================================================================================================
touch_cells:
        ld      a,(gk_x)
        ld      d,a
        ld      a,(gk_y)
        ld      e,a
        ld      bc,7*256+15
        call    box_cells
        ld      a,(gk_r0)
        ld      b,a
.row:   ld      a,(gk_c0)
        ld      c,a
.col:   push    bc
        call    cell_ptr
        ld      d,(hl)                  ; the kind
        ld      b,l                     ; the cell's index, low and high
        ld      a,h
        sub     MAP_HI
        ld      c,a
        ld      a,d
        or      64
        ld      l,a
        ld      h,KT_HI
        ld      a,(hl)
        and     a
        jr      z,.skip
        ld      a,EVN_TILE
        call    raise
.skip:  pop     bc
        ld      a,(gk_c1)
        cp      c
        jr      z,.next
        inc     c
        jr      .col
.next:  ld      a,(gk_r1)
        cp      b
        ret     z
        inc     b
        jr      .row

; ============================================================================================================
; Actors (section 10): moving, then touching.
; ============================================================================================================

; The actors' own rules (section 10), in the actors' order: each live actor runs the `every` rules of its kind whose time
; it is, in the rule table's order (atick_off, atick_list). The actor is the event's: gk_ev says so for the code.
move_actors:
        ld      a,(gk_nact)
        and     a
        ret     z
        ld      (gk_acnt),a
        xor     a
        ld      (gk_aidx),a
.actor: ld      a,(gk_aidx)
        call    actor_addr
        inc     hl
        ld      a,(hl)                  ; alive?
        and     a
        jp      z,.next
        dec     hl
        ld      a,(hl)                  ; its kind: where its list starts and ends
        ld      l,a
        ld      h,0
        ld      de,atick_off
        add     hl,de
        ld      a,(hl)
        ld      (gk_apos),a
        inc     hl
        ld      a,(hl)
        ld      (gk_aend),a
.rule:  ld      a,(gk_apos)
        ld      hl,gk_aend
        cp      (hl)
        jp      nc,.next
        ld      a,(gk_aidx)             ; still there? (a rule may have removed it)
        call    actor_addr
        inc     hl
        ld      a,(hl)
        and     a
        jp      z,.next
        ld      a,(gk_apos)
        ld      e,a
        ld      d,0
        ld      hl,atick_list
        add     hl,de
        ld      l,(hl)                  ; the rule's number
        ld      h,0
        add     hl,hl
        add     hl,hl
        add     hl,hl
        ld      de,rules
        add     hl,de
        push    hl
        pop     iy
        ld      a,(iy+3)                ; its place in gk_every: 0 when the tick is a multiple of its number
        add     a,a
        ld      l,a
        ld      h,0
        ld      de,gk_every
        add     hl,de
        ld      a,(hl)
        inc     hl
        or      (hl)
        jp      nz,.nextrule
        ld      a,EVN_ACTOR
        ld      (gk_ev),a
        ld      a,(gk_aidx)
        ld      (gk_ev+1),a
        ld      a,(iy+1)
        ld      (gk_ev+3),a
        ld      l,(iy+6)
        ld      h,(iy+7)
        ld      de,rule_code
        add     hl,de
        push    hl
        pop     ix
        call    run_code
.nextrule:
        ld      hl,gk_apos
        inc     (hl)
        jp      .rule
.next:  ld      hl,gk_aidx
        inc     (hl)
        ld      a,(hl)
        ld      hl,gk_acnt
        cp      (hl)
        jp      c,.actor
        ret

; IY = the kind of the actor at IX.
kind_of:
        ld      a,(ix+0)
        add     a,a
        add     a,a
        add     a,a
        ld      e,a
        ld      d,0
        ld      iy,actor_kinds
        add     iy,de
        ret

touch_actors:
        ld      ix,gk_actors
        ld      a,(gk_nact)
        and     a
        ret     z
        ld      b,a
        xor     a
        ld      (gk_s5),a
.next:  push    bc
        ld      a,(ix+1)
        and     a
        jr      z,.skip
        call    kind_of
        ld      a,(ix+2)                ; the player's x < the actor's x + w
        add     a,(iy+3)
        jr      c,.c1
        ld      c,a
        ld      a,(gk_x)
        cp      c
        jr      nc,.skip
.c1:    ld      a,(gk_x)                ; the actor's x < the player's x + 8
        add     a,8
        jr      c,.c2
        ld      c,a
        ld      a,(ix+2)
        cp      c
        jr      nc,.skip
.c2:    ld      a,(ix+3)                ; the player's y < the actor's y + h
        add     a,(iy+4)
        jr      c,.c3
        ld      c,a
        ld      a,(gk_y)
        cp      c
        jr      nc,.skip
.c3:    ld      a,(gk_y)                ; the actor's y < the player's y + 16
        add     a,16
        ld      c,a
        ld      a,(ix+3)
        cp      c
        jr      nc,.skip
        ld      a,(gk_s5)
        ld      b,a
        ld      d,(ix+0)
        ld      c,0
        ld      a,EVN_ACTOR
        call    raise
.skip:  ld      a,(gk_s5)
        inc     a
        ld      (gk_s5),a
        ld      de,ACT_SIZE
        add     ix,de
        pop     bc
        djnz    .next
        ret

; ============================================================================================================
; The picture: the sprites and the status bar follow the state (nothing here changes the game).
; ============================================================================================================

; HL = a position (signed), E = the most: A = it kept within 0 to E.
clamp:  bit     7,h
        jr      nz,.zero
        ld      a,h
        and     a
        jr      nz,.max
        ld      a,l
        cp      e
        ret     c
        ret     z
.max:   ld      a,e
        ret
.zero:  xor     a
        ret

gk_sync:
        call    gk_sync_main
        jp      xs_update

; The counters the game shows beyond score, lives and air: on the status bar's last row, a name and five digits.
xs_update:
        ld      a,(xs_n)
        and     a
        ret     z
        ld      b,a
        ld      ix,xs_table
        ld      iy,gk_xs
.n:     push    bc
        ld      a,(ix+0)
        add     a,a
        ld      e,a
        ld      d,0
        ld      hl,gk_score
        add     hl,de
        ld      e,(hl)
        inc     hl
        ld      d,(hl)
        ld      a,(gk_xforce)
        and     a
        jr      nz,.draw
        ld      a,(iy+0)
        cp      e
        jr      nz,.draw
        ld      a,(iy+1)
        cp      d
        jr      z,.skip
.draw:  ld      (iy+0),e
        ld      (iy+1),d
        push    de
        ld      a,(gk_xforce)
        and     a
        jr      z,.nolabel
        ld      a,$47
        ld      (txt_attr),a
        ld      b,23
        ld      c,(ix+1)
        call    print_at
        push    ix
        pop     hl
        inc     hl
        inc     hl
        call    print_str
.nolabel:
        ld      a,$4E
        ld      (txt_attr),a
        ld      a,(ix+1)
        add     a,7
        ld      c,a
        ld      b,23
        call    print_at
        pop     hl
        call    print_dec5
.skip:  ld      de,9
        add     ix,de
        inc     iy
        inc     iy
        pop     bc
        djnz    .n
        xor     a
        ld      (gk_xforce),a
        ret

gk_sync_main:
        ld      iy,sprites              ; the player
        ld      a,(gk_x)
        ld      l,a
        ld      h,0
        ld      de,-4
        add     hl,de
        ld      e,240
        call    clamp
        ld      (iy+SP_X),a
        ld      a,(gk_y)
        ld      (iy+SP_Y),a
        ld      a,$46
        ld      (iy+SP_COLOUR),a
        ld      a,(gk_tick)
        rrca
        rrca
        and     1
        ld      c,a                     ; the legs
        ld      a,(gk_mode)
        cp      MODE_CLIMB
        jr      nz,.nclimb
        ld      a,4
        add     a,c
        jr      .frame
.nclimb:
        ld      a,(gk_in)
        and     KEY_LEFT+KEY_RIGHT
        jr      nz,.walk
        ld      c,0
.walk:  ld      a,(gk_face)
        cp      1
        ld      a,0
        jr      z,.base
        ld      a,2
.base:  add     a,c
.frame: ld      (iy+SP_FRAME),a
        ld      a,(gk_phase)            ; shown, unless it is dying and blinks off
        cp      PH_DYING
        jr      nz,.show
        ld      a,(gk_dying)
        and     4
        jr      z,.show
        res     0,(iy+SP_STATE)
        jr      .actors
.show:  set     0,(iy+SP_STATE)
.actors:
        ld      a,(gk_nact)
        and     a
        jp      z,.status
        ld      b,a
        ld      ix,gk_actors
        ld      iy,sprites+SPR_SIZE
.act:   push    bc
        ld      a,(ix+1)
        and     a
        jr      z,.hide
        call    kind_hl
        ld      de,3
        add     hl,de
        ld      a,(hl)                  ; w
        ld      (gk_s0),a
        inc     hl
        ld      a,(hl)                  ; h
        ld      (gk_s1),a
        inc     hl
        inc     hl
        ld      a,(gk_tick)
        rrca
        rrca
        rrca
        and     1
        add     a,(hl)                  ; the frame
        ld      (iy+SP_FRAME),a
        inc     hl
        ld      a,(hl)
        ld      (iy+SP_COLOUR),a
        ld      a,(gk_s0)               ; x + w / 2 - 8
        srl     a
        ld      e,a
        ld      d,0
        ld      l,(ix+2)
        ld      h,0
        add     hl,de
        ld      de,-8
        add     hl,de
        ld      e,240
        call    clamp
        ld      (iy+SP_X),a
        ld      a,(gk_s1)               ; y + h - 16
        ld      e,a
        ld      d,0
        ld      l,(ix+3)
        ld      h,0
        add     hl,de
        ld      de,-16
        add     hl,de
        ld      e,144
        call    clamp
        ld      (iy+SP_Y),a
        set     0,(iy+SP_STATE)
        jr      .nxt
.hide:  res     0,(iy+SP_STATE)
.nxt:   ld      de,ACT_SIZE
        add     ix,de
        ld      de,SPR_SIZE
        add     iy,de
        pop     bc
        djnz    .act
.status:
        ld      hl,(gk_score)           ; the numbers on the status bar
        ld      de,(score)
        and     a
        sbc     hl,de
        jr      z,.s1
        ld      hl,(gk_score)
        ld      (score),hl
        ld      a,1
        ld      (status_dirty),a
.s1:    ld      a,(gk_lives)
        ld      hl,lives
        cp      (hl)
        jr      z,.s2
        ld      (hl),a
        ld      a,1
        ld      (status_dirty),a
.s2:    ld      hl,(gk_air)
        ld      a,h
        and     a
        ld      a,l
        jr      z,.small
        ld      a,255
.small: cp      225
        jr      c,.a
        ld      a,224
.a:     ld      hl,air
        cp      (hl)
        ret     z
        ld      (hl),a
        ld      a,1
        ld      (status_dirty),a
        ret

; HL = the kind record of the actor at IX.
kind_hl:
        ld      a,(ix+0)
        add     a,a
        add     a,a
        add     a,a
        ld      e,a
        ld      d,0
        ld      hl,actor_kinds
        add     hl,de
        ret
