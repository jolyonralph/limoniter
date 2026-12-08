
; ============================================================================================================
; The demo's game: a stub to show the layer working. A player moves with the keys (Q A O P and space, the cursor
; keys, Kempston), picks up the diamonds (the cell is redrawn), and DEMO_ENEMIES bugs patrol left and right, each
; at its own height. The rules of a real game replace GAME_INIT and GAME_TICK.
; ============================================================================================================

DEMO_PLAYER_X   equ     24
DEMO_PLAYER_Y   equ     136             ; standing on the floor, which is row 19

game_init:
        ld      hl,room_map
        ld      de,map
        ld      bc,MAP_SIZE
        ldir
        call    draw_room
        ld      hl,room_title
        ld      (room_name_ptr),hl
        ld      a,3
        ld      (lives),a
        ld      a,224
        ld      (air),a
        call    status_draw
        ld      ix,sprites              ; sprite 0: the player
        ld      (ix+SP_STATE),1
        ld      (ix+SP_X),DEMO_PLAYER_X
        ld      (ix+SP_Y),DEMO_PLAYER_Y
        ld      (ix+SP_FRAME),0
        ld      (ix+SP_COLOUR),6        ; yellow
        ld      a,1+DEMO_ENEMIES
        ld      (sprite_count),a
        if      DEMO_ENEMIES > 0
        ld      b,DEMO_ENEMIES
        ld      c,1
        ld      de,SPR_SIZE
        add     ix,de
.enemy: ld      (ix+SP_STATE),1
        ld      a,c
        add     a,a
        add     a,a
        add     a,a
        add     a,c
        add     a,c                     ; 10 a bug, so they start apart
        add     a,20
        ld      (ix+SP_X),a
        ld      a,c
        add     a,a
        add     a,a
        add     a,a
        add     a,a                     ; 16 a bug: each at its own height
        sub     8
        ld      (ix+SP_Y),a
        ld      a,c
        and     1
        add     a,2
        ld      (ix+SP_FRAME),a
        ld      a,c
        and     3
        inc     a
        ld      (ix+SP_COLOUR),a        ; blue, red, magenta, green
        ld      a,c
        and     1
        ld      a,1                     ; walking right at 1, or left at -1 or -2
        jr      z,.dir
        ld      a,$FE
.dir:   ld      (ix+SP_USER),a
        inc     c
        add     ix,de
        djnz    .enemy
        endif
        ret

game_tick:
        ld      ix,sprites
        ld      a,(input_bits)
        ld      b,a
        ld      a,(ix+SP_X)
        bit     IN_RIGHT,b
        jr      z,.not_right
        add     a,2
        cp      241
        jr      c,.not_right
        ld      a,240
.not_right:
        bit     IN_LEFT,b
        jr      z,.not_left
        sub     2
        jr      nc,.not_left
        xor     a
.not_left:
        ld      (ix+SP_X),a
        ld      a,(ix+SP_Y)
        bit     IN_DOWN,b
        jr      z,.not_down
        add     a,2
        cp      145
        jr      c,.not_down
        ld      a,144
.not_down:
        bit     IN_UP,b
        jr      z,.not_up
        sub     2
        jr      nc,.not_up
        xor     a
.not_up:
        ld      (ix+SP_Y),a
        ld      a,b                     ; the legs move while it does
        and     1<<IN_RIGHT | 1<<IN_LEFT | 1<<IN_DOWN | 1<<IN_UP
        ld      a,0
        jr      z,.frame
        ld      a,(frames)
        rrca
        rrca
        rrca
        and     1
.frame: ld      (ix+SP_FRAME),a
        ld      a,(input_new)           ; fire: ten points, and a blip
        bit     IN_FIRE,a
        jr      z,.no_fire
        ld      hl,10
        call    add_score
        xor     a
        call    play_effect
.no_fire:
        ld      a,(ix+SP_X)             ; a diamond under the middle of the player?
        add     a,8
        rrca
        rrca
        rrca
        and     $1F
        ld      c,a
        ld      a,(ix+SP_Y)
        add     a,8
        rrca
        rrca
        rrca
        and     $1F
        ld      b,a
        push    bc
        call    get_map_cell
        pop     bc
        cp      4
        jr      nz,.no_diamond
        xor     a
        call    queue_cell              ; the cell is empty now, and redrawn
        ld      hl,50
        call    add_score
        ld      a,2
        call    play_effect
        ld      a,5
        ld      b,3
        call    flash_border
.no_diamond:
        if      DEMO_ENEMIES > 0
        ld      b,DEMO_ENEMIES
        ld      ix,sprites+SPR_SIZE
.bug:   ld      a,(ix+SP_X)
        add     a,(ix+SP_USER)
        ld      (ix+SP_X),a
        cp      9
        jr      c,.turn
        cp      232
        jr      c,.walk
.turn:  ld      a,(ix+SP_USER)
        neg
        ld      (ix+SP_USER),a
        ld      a,1
        call    play_effect_if_first
.walk:  ld      a,(frames)
        rrca
        rrca
        rrca
        rrca
        and     1
        ld      c,a
        ld      a,(ix+SP_FRAME)
        and     $FE
        or      c
        ld      (ix+SP_FRAME),a
        ld      de,SPR_SIZE
        add     ix,de
        djnz    .bug
        endif
        ld      a,(ticks_done)          ; the air goes down a little every 32 ticks
        and     31
        ret     nz
        ld      a,(air)
        sub     2
        ret     c
        ld      (air),a
        ld      a,1
        ld      (status_dirty),a
        ret

; The bug at the start of the table is the only one that makes a sound at the turn.
play_effect_if_first:
        push    ix
        pop     hl
        ld      de,sprites+SPR_SIZE
        or      a
        sbc     hl,de
        ret     nz
        ld      a,1
        jp      play_effect

; HL points added to the score.
add_score:
        push    de
        ld      de,(score)
        add     hl,de
        ld      (score),hl
        ld      a,1
        ld      (status_dirty),a
        pop     de
        ret
