; ============================================================================================================
; The Next's own part of the engine: start-up (the machine's registers, palettes, sprite patterns, the tilemap),
; the border, and the effects on the AY. The frame loop, the interrupt and the input are frame.asm's.
; ============================================================================================================

; A register of the Next: D = its number, E = the value.
nextreg_de:
        ld      bc,PORT_REG
        out     (c),d
        inc     b                       ; $253B
        out     (c),e
        ret

init_runtime:
        ld      hl,WS                   ; the workspace, from the map to the last variable, to zero
        ld      de,WS+1
        ld      bc,vars_end-WS-1
        ld      (hl),0
        ldir
        ld      hl,IM2_TABLE            ; the vector table, and the jump it finds
        ld      de,IM2_TABLE+1
        ld      bc,256
        ld      (hl),IM2_JUMP & 255
        ldir
        ld      a,$C3
        ld      (IM2_JUMP),a
        ld      hl,isr
        ld      (IM2_JUMP+1),hl
        ld      a,IM2_TABLE >> 8
        ld      i,a
        im      2
        ld      hl,default_keys
        ld      de,key_table
        ld      bc,10
        ldir
        ld      a,1<<SRC_KEYS | 1<<SRC_CURSOR | 1<<SRC_KEMPSTON
        ld      (input_mode),a
        ld      a,$C9                   ; RET: no music
        ld      (music_hook),a
        call    next_setup
        xor     a
        ld      (border_base),a
        jp      set_border

; The Next's hardware set up for the game: 28 MHz, the ULA off, the palettes, the sprite patterns, the tile pictures
; and the tilemap (cleared, all transparent), the sprites on, the AY quiet.
next_setup:
        ld      de,NR_SPEED*256+3       ; 28 MHz
        call    nextreg_de
        ld      de,NR_ULA_CTRL*256+$80  ; the ULA's picture off: the tilemap is all there is
        call    nextreg_de
        ld      de,NR_SPRITE_LAYERS*256+3       ; sprites shown, over the border too; the layers' order: sprites on top
        call    nextreg_de
        ; The sprites' palette: the Next's own 256 colours, one for each value of a pixel (RRRGGGBB).
        ld      de,NR_PALETTE_CTRL*256+$20      ; the sprites' first palette is the one written
        call    nextreg_de
        ld      de,NR_PALETTE_INDEX*256+0
        call    nextreg_de
        ld      a,NR_PALETTE_8
        ld      bc,PORT_REG
        out     (c),a
        inc     b
        xor     a
.spal:  out     (c),a
        inc     a
        jr      nz,.spal
        ; The tilemap's palette: 256 colours of 9 bits each, from the game's table.
        ld      de,NR_PALETTE_CTRL*256+$30      ; the tilemap's first palette
        call    nextreg_de
        ld      de,NR_PALETTE_INDEX*256+0
        call    nextreg_de
        ld      a,NR_PALETTE_9
        ld      bc,PORT_REG
        out     (c),a
        inc     b
        ld      hl,tile_palette
        ld      d,0                     ; 256 colours of two bytes: D counts to 0
.tpal:  ld      a,(hl)
        inc     hl
        out     (c),a
        ld      a,(hl)
        inc     hl
        out     (c),a
        dec     d
        jr      nz,.tpal
        ; The sprite patterns, in order from the first.
        ld      bc,PORT_SPRITE
        xor     a
        out     (c),a
        ld      hl,patterns
        ld      d,PATTERN_COUNT
.pat:   ld      bc,PORT_PATTERN         ; B = 0: 256 bytes
        otir
        dec     d
        jr      nz,.pat
        ; The tile pictures, to where the tilemap's hardware reads them.
        ld      hl,tile_gfx
        ld      de,TILE_DEFS
        ld      bc,32*32
        ldir
        ld      hl,ui_tiles
        ld      de,TILE_DEFS+T_BAR*32
        ld      bc,10*32
        ldir
        ld      hl,font_tiles
        ld      de,TILE_DEFS+T_FONT*32
        ld      bc,96*32
        ldir
        ; The tilemap: every cell the clear tile (nothing shows), until the room and the status bar are drawn.
        ld      hl,TILEMAP
        ld      bc,40*32
.clr:   ld      (hl),T_CLEAR
        inc     hl
        ld      (hl),0                  ; its attribute: palette 0
        inc     hl
        dec     bc
        ld      a,b
        or      c
        jr      nz,.clr
        ld      hl,TILEMAP+((TOP_ROW+PLAY_ROWS)*40+LEFT_COL)*2  ; the status bar's cells are letters' background: spaces
        ld      c,4
.srow:  ld      b,32
        push    hl
.scell: ld      (hl),T_FONT
        inc     hl
        ld      (hl),TEXT_PALETTE<<4
        inc     hl
        djnz    .scell
        pop     hl
        ld      de,80
        add     hl,de
        dec     c
        jr      nz,.srow
        ld      de,NR_TILEMAP_BASE*256+(TILEMAP>>8)
        call    nextreg_de
        ld      de,NR_TILEDEFS_BASE*256+(TILE_DEFS>>8)
        call    nextreg_de
        ld      de,NR_TILEMAP_ATTR*256+0
        call    nextreg_de
        ld      de,NR_TILEMAP_CTRL*256+$80      ; the tilemap on: 40 x 32, with an attribute byte for each tile
        call    nextreg_de
        ; The AY quiet: no tone or noise on any channel, no volume.
        ld      de,7*256+$3F
        call    ay_write
        ld      de,8*256+0
        call    ay_write
        ld      de,9*256+0
        call    ay_write
        ld      de,10*256+0
        jp      ay_write

; ============================================================================================================
; The border: with the ULA off, the colour behind the tilemap (NextReg $4A) is what shows in the tilemap's clear
; margins. A = a Spectrum colour 0 to 7.
; ============================================================================================================
set_border:
        and     7
        ld      e,a
        ld      d,0
        ld      hl,border_rgb
        add     hl,de
        ld      e,(hl)
        ld      d,NR_FALLBACK
        jp      nextreg_de

border_rgb:     db      $00,$03,$E0,$E2,$1C,$1F,$FC,$FF         ; black blue red magenta green cyan yellow white

; The border a colour, for good: A = colour.
set_border_base:
        ld      (border_base),a
        jr      set_border

; The border a colour for some frames, then back to what it was: A = colour, B = frames.
flash_border:
        ld      (flash_colour),a
        ld      a,b
        ld      (flash_left),a
        ld      a,(flash_colour)
        jr      set_border

border_tick:
        ld      a,(flash_left)
        and     a
        ret     z
        dec     a
        ld      (flash_left),a
        jr      z,.end
        ld      a,(flash_colour)
        jr      set_border
.end:   ld      a,(border_base)
        jr      set_border

; ============================================================================================================
; Effects on the AY. An effect is a list of segments (frames, period word, step word, kind, volume) ended by a 0:
; for that many frames channel A plays a tone (kind 0, the period of the chip's 12 bits) or noise (kind 1, its
; period 0 to 31), the period moving by `step` each frame. `effect_table` is a word for each effect.
; ============================================================================================================

; The AY register D set to E.
ay_write:
        ld      bc,PORT_AY_SELECT
        out     (c),d
        ld      b,PORT_AY_DATA>>8
        out     (c),e
        ret

play_effect:                            ; A = the effect's number
        add     a,a
        ld      l,a
        ld      h,0
        ld      de,effect_table
        add     hl,de
        ld      a,(hl)
        inc     hl
        ld      h,(hl)
        ld      l,a
        ld      (fx_seg),hl
next_segment:
        ld      hl,(fx_seg)
        ld      a,(hl)
        and     a
        jr      z,.end
        ld      (fx_left),a
        inc     hl
        ld      a,(hl)
        ld      (fx_period),a
        inc     hl
        ld      a,(hl)
        ld      (fx_period+1),a
        inc     hl
        ld      a,(hl)
        ld      (fx_step),a
        inc     hl
        ld      a,(hl)
        ld      (fx_step+1),a
        inc     hl
        ld      a,(hl)
        ld      (fx_kind),a
        inc     hl
        ld      a,(hl)
        ld      (fx_vol),a
        inc     hl
        ld      (fx_seg),hl
        ret
.end:   xor     a
        ld      (fx_left),a
        if      MUSIC
        inc     a
        ld      (ay_forces),a           ; the song's notes come back to channel A: its registers are all written next frame
        endif
        ld      de,8*256+0              ; quiet
        jp      ay_write

sound_frame:
        ld      a,(fx_left)
        and     a
        ret     z
        if      MUSIC
        ld      a,1
        ld      (ay_forces),a           ; the effect takes channel A of the first AY: the song writes it all again next frame
        endif
        ld      a,(fx_kind)
        and     a
        jr      nz,.noise
        ld      a,(fx_period)           ; the tone's period, to channel A's registers 0 and 1
        ld      e,a
        ld      d,0
        call    ay_write
        ld      a,(fx_period+1)
        ld      e,a
        ld      d,1
        call    ay_write
        if      MUSIC
        ld      a,(AY_SHADOW+7)         ; the song's mixer (all quiet if there is none), with channel A the effect's
        and     $36
        or      $08
        ld      e,a
        ld      d,7
        else
        ld      de,7*256+$3E            ; the tone on channel A only
        endif
        call    ay_write
        jr      .level
.noise: ld      a,(fx_period)
        and     $1F
        ld      e,a
        ld      d,6
        call    ay_write
        if      MUSIC
        ld      a,(AY_SHADOW+7)
        and     $36
        or      $01
        ld      e,a
        ld      d,7
        else
        ld      de,7*256+$37            ; the noise on channel A only
        endif
        call    ay_write
.level: ld      a,(fx_vol)
        ld      e,a
        ld      d,8
        call    ay_write
        ld      hl,(fx_period)          ; the period moves on, and keeps to 1 to 4095
        ld      de,(fx_step)
        add     hl,de
        ld      a,h
        and     $0F
        ld      h,a
        or      l
        jr      nz,.keep
        inc     l
.keep:  ld      (fx_period),hl
        ld      hl,fx_left
        dec     (hl)
        ret     nz
        jp      next_segment
