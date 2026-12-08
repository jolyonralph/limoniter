; ============================================================================================================
; Limoniter chip song player for the AY-3-8910 / 8912 (Z80). Apache-2.0.
;
; Plays a song of the chip tracker (src/chiptrack/mod.rs) exactly as the tracker's own replayer does (replay.rs):
; one call of `ay_frame` a frame (50 times a second) runs the rows, the effects, the instruments' tables and the
; envelope, and writes the AY's registers that changed. The song is data (SONG.md: `chiptrack::z80`), in the compact
; form the exporter makes; this code and its tables are the same for every song.
;
;   ay_init       HL = a song's data: starts it from the beginning (and writes the chip quiet).
;   ay_frame      once a frame. Does nothing while no song plays.
;   ay_stop       silences the chip and stops the song.   ay_pause / ay_resume   hold it and let it go on.
;
; Ports: $FFFD selects a register, $BFFD writes it (the 128K's). A song for more than one AY (the Next's three) first
; selects the chip with $FFFD (value $FF, $FE, $FD), as the Next does, and leaves the first one selected.
;
; Memory: the includer defines AY_WS (the player's workspace, AY_WS_SIZE bytes, not on the tape) before this; the
; tables at the end are the code's own, and ay_end is where the code and its tables stop.
;
; A frame's work, worst case, is stated in chiptrack/z80.rs (measured by its tests).
; ============================================================================================================

; A channel's record (36 bytes, 9 of them):
C_ON            equ     0               ; sounding
C_VOL           equ     1               ; the track's volume, 0 to 15
C_INST          equ     2               ; word: the instrument's data, 0 for none
C_POS           equ     4               ; 5 bytes: where each table (volume, arpeggio, pitch, mix, noise) is
C_TRIG          equ     9               ; the note started this frame
C_BASE          equ     10              ; word: the note's pitch in fine units (note * 16)
C_SLIDE         equ     12              ; word
C_TARGET        equ     14              ; word: the portamento's goal
C_HASTGT        equ     16
C_PORTA         equ     17
C_VSPD          equ     18
C_VDEP          equ     19
C_VPOS          equ     20
C_VIB           equ     21              ; this frame's vibrato, signed
C_EFF           equ     22
C_PAR           equ     23
C_DELAY         equ     24              ; the tick a delayed note starts at, 0 for none
C_DNOTE         equ     25              ; the delayed note, instrument and volume
C_DINST         equ     26
C_DVOL          equ     27
C_CUT           equ     28              ; the tick a note is cut at, 0 for none
C_NFX           equ     29              ; the 9xx noise period, 255 for none
C_LPITCH        equ     30              ; word: the pitch the last divider was made for
C_LDIV          equ     32              ; word: that divider (0: none yet)
C_TMASK         equ     34              ; bit n: the instrument has table n (volume, arpeggio, pitch, mix, noise)
AY_CH_SIZE      equ     36
AY_MAX_CH       equ     9

AY_CHANS        equ     AY_WS                   ; 9 channels
AY_SHADOW       equ     AY_WS+AY_MAX_CH*AY_CH_SIZE      ; 3 chips x 16 registers: what the chip holds
ay_vars         equ     AY_SHADOW+48
ay_song         equ     ay_vars                 ; word
ay_instab       equ     ay_vars+2               ; word
ay_pattab       equ     ay_vars+4               ; word
ay_order        equ     ay_vars+6               ; word
ay_cursor       equ     ay_vars+8               ; word: the next cell of the pattern
ay_olen         equ     ay_vars+10
ay_restart      equ     ay_vars+11
ay_units        equ     ay_vars+12              ; AY chips the song uses (1 or 3)
ay_speed        equ     ay_vars+13
ay_tick         equ     ay_vars+14
ay_t3           equ     ay_vars+15              ; tick mod 3
ay_pos          equ     ay_vars+16              ; the order position
ay_row          equ     ay_vars+17
ay_rows         equ     ay_vars+18              ; rows of the pattern playing
ay_run          equ     ay_vars+19              ; empty cells still to come in a run
ay_flags        equ     ay_vars+20              ; bit 0: a jump is pending, bit 1: a break
ay_jump         equ     ay_vars+21
ay_break        equ     ay_vars+22
ay_playing      equ     ay_vars+23
ay_looped       equ     ay_vars+24              ; the song has gone round (set; the program may clear it)
ay_ninst        equ     ay_vars+25
ay_force        equ     ay_vars+26              ; write every register of this chip, changed or not
ay_unit         equ     ay_vars+27
ay_mixer        equ     ay_vars+28
ay_nset         equ     ay_vars+29
ay_eset         equ     ay_vars+30
ay_k            equ     ay_vars+31
ay_cell         equ     ay_vars+32              ; 5 bytes: note, instrument, volume, effect, parameter
ay_forces       equ     ay_vars+37              ; 3 bytes: a chip whose registers all get written next frame (bit set by
                                                ; whoever else wrote to the chip; the player does it for ay_resume)
ay_amp          equ     ay_vars+40
ay_arp          equ     ay_vars+41
ay_ptab         equ     ay_vars+42
ay_mixv         equ     ay_vars+43
ay_noisev       equ     ay_vars+44
ay_tmp          equ     ay_vars+45
ay_pitch        equ     ay_vars+46              ; word
ay_frames       equ     ay_vars+48              ; word: frames played
AY_WS_SIZE      equ     AY_MAX_CH*AY_CH_SIZE+48+52

; ------------------------------------------------------------------------------------------------------------
ay_init:                                ; HL = the song
        ld      (ay_song),hl
        ld      a,(hl)
        ld      (ay_units),a
        inc     hl
        ld      a,(hl)
        ld      (ay_speed),a
        inc     hl
        ld      e,(hl)
        inc     hl
        ld      d,(hl)
        inc     hl
        ld      (ay_order),de
        ld      a,(hl)
        ld      (ay_olen),a
        inc     hl
        ld      a,(hl)
        ld      (ay_restart),a
        inc     hl
        ld      e,(hl)
        inc     hl
        ld      d,(hl)
        inc     hl
        ld      (ay_pattab),de
        ld      e,(hl)
        inc     hl
        ld      d,(hl)
        inc     hl
        ld      (ay_instab),de
        ld      a,(hl)
        ld      (ay_ninst),a
        ld      hl,AY_CHANS             ; every channel cleared, volume 15, no 9xx noise
        ld      de,AY_CHANS+1
        ld      bc,AY_MAX_CH*AY_CH_SIZE-1
        ld      (hl),0
        ldir
        ld      ix,AY_CHANS
        ld      de,AY_CH_SIZE
        ld      b,AY_MAX_CH
.ch:    ld      (ix+C_VOL),15
        ld      (ix+C_NFX),255
        add     ix,de
        djnz    .ch
        xor     a
        ld      (ay_tick),a
        ld      (ay_t3),a
        ld      (ay_pos),a
        ld      (ay_row),a
        ld      (ay_flags),a
        ld      (ay_looped),a
        ld      (ay_forces),a
        ld      (ay_forces+1),a
        ld      (ay_forces+2),a
        ld      (ay_force),a
        ld      (ay_frames),a
        ld      (ay_frames+1),a
        ld      (ay_paused),a
        call    ay_enter
        call    ay_quiet
        ld      a,1
        ld      (ay_playing),a
        ret

; The chip (every chip of the song) quiet: nothing sounding, volumes 0, registers 0 to 13 as a silent song has them.
ay_quiet:
        xor     a
        ld      (ay_unit),a
.unit:  ld      a,(ay_units)
        cp      1
        jp      z,.sel
        ld      a,(ay_unit)
        cpl
        ld      bc,$FFFD
        out     (c),a
.sel:   ld      a,(ay_unit)             ; this chip's shadow
        add     a,a
        add     a,a
        add     a,a
        add     a,a
        ld      e,a
        ld      d,0
        ld      hl,AY_SHADOW
        add     hl,de
        ld      d,0                     ; D = the register
.reg:   ld      a,d
        cp      7
        ld      e,0
        jp      nz,.val
        ld      e,$3F                   ; the mixer: no tone, no noise
.val:   ld      (hl),e
        inc     hl
        ld      bc,$FFFD
        out     (c),d
        ld      b,$BF
        out     (c),e
        inc     d
        ld      a,d
        cp      14                      ; registers 0 to 13
        jp      nz,.reg
        ld      a,(ay_unit)
        inc     a
        ld      (ay_unit),a
        ld      b,a
        ld      a,(ay_units)
        cp      b
        jp      nz,.unit
        cp      1
        ret     z
        ld      a,$FF                   ; the first chip stays selected
        ld      bc,$FFFD
        out     (c),a
        ret

; The chip silent (volumes 0, the mixer off) without forgetting what the song had put in its registers.
ay_silence:
        xor     a
        ld      (ay_unit),a
.unit:  ld      a,(ay_units)
        cp      1
        jp      z,.sel
        ld      a,(ay_unit)
        cpl
        ld      bc,$FFFD
        out     (c),a
.sel:   ld      d,7
        ld      e,$3F
        call    .put
        ld      d,8
        ld      e,0
        call    .put
        inc     d
        call    .put
        inc     d
        call    .put
        ld      a,(ay_unit)
        inc     a
        ld      (ay_unit),a
        ld      b,a
        ld      a,(ay_units)
        cp      b
        jp      nz,.unit
        cp      1
        ret     z
        ld      a,$FF
        ld      bc,$FFFD
        out     (c),a
        ret
.put:   ld      bc,$FFFD
        out     (c),d
        ld      b,$BF
        out     (c),e
        ret

ay_stop:
        call    ay_quiet
        xor     a
        ld      (ay_playing),a
        ret

ay_pause:
        ld      a,(ay_playing)
        or      a
        ret     z
        call    ay_silence
        xor     a
        ld      (ay_playing),a
        ld      a,1                     ; (the song was playing: ay_resume goes on with it)
        ld      (ay_paused),a
        ret

ay_resume:
        ld      a,(ay_paused)
        or      a
        ret     z
        xor     a
        ld      (ay_paused),a
        inc     a
        ld      (ay_playing),a
        ld      (ay_forces),a           ; every register written again, as the chip was quieted
        ld      (ay_forces+1),a
        ld      (ay_forces+2),a
        ret
ay_paused       equ     ay_vars+50

; ------------------------------------------------------------------------------------------------------------
; One frame.
; ------------------------------------------------------------------------------------------------------------
ay_frame:
        ld      a,(ay_playing)
        or      a
        ret     z
        ld      a,(ay_tick)
        or      a
        call    z,ay_start_row
        ld      a,(ay_units)            ; the effects of every channel
        ld      b,a
        add     a,a
        add     a,b
        ld      b,a
        ld      ix,AY_CHANS
.fx:    push    bc
        call    ay_effects
        pop     bc
        ld      de,AY_CH_SIZE
        add     ix,de
        djnz    .fx
        ld      ix,AY_CHANS             ; the registers of every chip
        ld      iy,AY_SHADOW
        xor     a
        ld      (ay_unit),a
.unit:  call    ay_unit_regs
        ld      a,(ay_unit)
        inc     a
        ld      (ay_unit),a
        ld      b,a
        ld      a,(ay_units)
        cp      b
        jp      nz,.unit
        cp      1
        jp      z,.sel0
        ld      a,$FF                   ; the first chip stays selected
        ld      bc,$FFFD
        out     (c),a
.sel0:  ld      hl,(ay_frames)
        inc     hl
        ld      (ay_frames),hl
        ld      a,(ay_tick)
        inc     a
        ld      (ay_tick),a
        ld      hl,ay_t3
        inc     (hl)
        ld      b,a
        ld      a,(hl)
        cp      3
        jp      c,.t3
        ld      (hl),0
.t3:    ld      a,b
        ld      hl,ay_speed
        cp      (hl)
        ret     c                       ; tick < speed: the row goes on
        xor     a
        ld      (ay_tick),a
        ld      (ay_t3),a
        jp      ay_next_row

; ------------------------------------------------------------------------------------------------------------
; The pattern: the cursor goes through its cells in order, row by row, `channels` cells a row.
; A cell is a control byte, then the fields it says: bit 0 note, bit 1 instrument, bit 2 volume, bit 3 effect and
; parameter. A control byte with bit 7 set is a run of empty cells: this one and the number in its low 7 bits more.
; ------------------------------------------------------------------------------------------------------------
ay_read_cell:                           ; -> ay_cell (HL is kept)
        push    hl
        ld      hl,ay_cell
        xor     a
        ld      (hl),a
        inc     hl
        ld      (hl),a
        inc     hl
        ld      (hl),a
        inc     hl
        ld      (hl),a
        inc     hl
        ld      (hl),a
        ld      a,(ay_run)
        or      a
        jp      z,.read
        dec     a
        ld      (ay_run),a
        pop     hl
        ret
.read:  ld      hl,(ay_cursor)
        ld      a,(hl)
        inc     hl
        bit     7,a
        jp      z,.cell
        and     127
        ld      (ay_run),a
        ld      (ay_cursor),hl
        pop     hl
        ret
.cell:  ld      c,a
        ld      de,ay_cell
        bit     0,c
        jp      z,.n1
        ld      a,(hl)
        inc     hl
        ld      (de),a
.n1:    inc     de
        bit     1,c
        jp      z,.n2
        ld      a,(hl)
        inc     hl
        ld      (de),a
.n2:    inc     de
        bit     2,c
        jp      z,.n3
        ld      a,(hl)
        inc     hl
        ld      (de),a
.n3:    inc     de
        bit     3,c
        jp      z,.n4
        ld      a,(hl)
        inc     hl
        ld      (de),a
        inc     de
        ld      a,(hl)
        inc     hl
        ld      (de),a
.n4:    ld      (ay_cursor),hl
        pop     hl
        ret

; The pattern at ay_pos from its row ay_row (a row that isn't there is row 0).
ay_enter:
        ld      a,(ay_pos)
        ld      e,a
        ld      d,0
        ld      hl,(ay_order)
        add     hl,de
        ld      a,(hl)                  ; the pattern's number
        add     a,a
        ld      e,a
        ld      d,0
        ld      hl,(ay_pattab)
        add     hl,de
        ld      e,(hl)
        inc     hl
        ld      d,(hl)
        ex      de,hl
        ld      a,(hl)                  ; its rows
        ld      (ay_rows),a
        inc     hl
        ld      (ay_cursor),hl
        xor     a
        ld      (ay_run),a
        ld      a,(ay_row)
        ld      hl,ay_rows
        cp      (hl)
        jp      c,.fits
        xor     a
        ld      (ay_row),a
.fits:  or      a
        ret     z
        ld      b,a                     ; skip the rows before it
.row:   push    bc
        ld      a,(ay_units)
        ld      b,a
        add     a,a
        add     a,b
        ld      b,a
.cell:  call    ay_read_cell
        djnz    .cell
        pop     bc
        djnz    .row
        ret

; The next row: along the pattern, or as a jump or a break says, or to the song's restart.
ay_next_row:
        ld      a,(ay_flags)
        ld      e,a                     ; E = what was asked for
        xor     a
        ld      (ay_flags),a
        ld      a,(ay_pos)
        ld      c,a                     ; C = the new position
        ld      a,(ay_row)
        inc     a
        ld      b,a                     ; B = the new row
        bit     0,e
        jp      z,.nojump
        ld      a,(ay_jump)
        cp      c
        jp      z,.back
        jp      nc,.fwd
.back:  ld      a,1                     ; to this position or an earlier one: the song has gone round
        ld      (ay_looped),a
.fwd:   ld      a,(ay_jump)
        ld      c,a
        ld      b,0
        bit     1,e
        jp      z,.chk
        ld      a,(ay_break)
        ld      b,a
        jp      .chk
.nojump:
        bit     1,e
        jp      z,.nobrk
        inc     c
        ld      a,(ay_break)
        ld      b,a
        jp      .chk
.nobrk: ld      a,b
        ld      hl,ay_rows
        cp      (hl)
        jp      c,.chk                  ; still in the pattern
        inc     c
        ld      b,0
.chk:   ld      a,c
        ld      hl,ay_olen
        cp      (hl)
        jp      c,.in
        ld      a,1                     ; past the last position: the restart
        ld      (ay_looped),a
        ld      a,(ay_restart)
        ld      c,a
        ld      a,e
        and     3
        jp      nz,.in
        ld      b,0
.in:    ld      a,(ay_pos)              ; the same position and the next row: the cursor is already there
        cp      c
        jp      nz,.enter
        ld      a,(ay_row)
        inc     a
        cp      b
        jp      nz,.enter
        ld      hl,ay_rows
        cp      (hl)
        jp      nc,.enter
        ld      (ay_row),a
        ret
.enter: ld      a,c
        ld      (ay_pos),a
        ld      a,b
        ld      (ay_row),a
        jp      ay_enter

; A row begins: each channel reads its cell.
ay_start_row:
        ld      a,(ay_units)
        ld      b,a
        add     a,a
        add     a,b
        ld      b,a
        ld      ix,AY_CHANS
.ch:    push    bc
        call    ay_read_cell
        ld      a,(ay_cell+3)
        ld      (ix+C_EFF),a
        ld      a,(ay_cell+4)
        ld      (ix+C_PAR),a
        xor     a
        ld      (ix+C_DELAY),a
        ld      (ix+C_CUT),a
        ld      (ix+C_VIB),a
        ld      a,(ay_cell+3)
        cp      $E
        jp      nz,.now
        ld      a,(ay_cell+4)
        and     $F0
        cp      $D0
        jp      nz,.now
        ld      a,(ay_cell+4)
        and     15
        jp      z,.now
        ld      (ix+C_DELAY),a          ; EDx: the note waits for tick x
        ld      a,(ay_cell)
        ld      (ix+C_DNOTE),a
        ld      a,(ay_cell+1)
        ld      (ix+C_DINST),a
        ld      a,(ay_cell+2)
        ld      (ix+C_DVOL),a
        jp      .next
.now:   call    ay_apply
.next:  pop     bc
        ld      de,AY_CH_SIZE
        add     ix,de
        djnz    .ch
        ret

; The cell in ay_cell takes effect on the channel at IX.
ay_apply:
        ld      a,(ay_cell+1)           ; the instrument
        or      a
        jp      z,.noinst
        ld      b,a
        ld      a,(ay_ninst)
        cp      b
        jp      c,.noone                ; there isn't one that number
        ld      a,b
        dec     a
        add     a,a
        ld      e,a
        ld      d,0
        ld      hl,(ay_instab)
        add     hl,de
        ld      e,(hl)
        inc     hl
        ld      d,(hl)
        ld      (ix+C_INST),e
        ld      (ix+C_INST+1),d
        ex      de,hl                   ; which tables it has; the position of one it hasn't is 0 (as the replayer's is)
        ld      bc,4
        add     hl,bc
        ld      b,5
        ld      c,0
.mask:  ld      e,(hl)
        inc     hl
        ld      d,(hl)
        inc     hl
        ld      a,d
        or      e
        add     a,255                   ; carry if there is a table
        rr      c
        djnz    .mask
        srl     c
        srl     c
        srl     c
        ld      (ix+C_TMASK),c
        push    ix
        pop     hl
        ld      de,C_POS
        add     hl,de
        ld      a,c
        ld      b,5
.zero:  rrca
        jp      c,.has
        ld      (hl),0
.has:   inc     hl
        djnz    .zero
        jp      .noinst
.noone: xor     a                       ; no such instrument: sounds as the defaults, positions left alone
        ld      (ix+C_INST),a
        ld      (ix+C_INST+1),a
        ld      (ix+C_TMASK),a
.noinst:
        ld      a,(ay_cell+2)           ; the volume column
        or      a
        jp      z,.novol
        dec     a
        cp      16
        jp      c,.vol
        ld      a,15
.vol:   ld      (ix+C_VOL),a
.novol:
        ld      a,(ay_cell)             ; the note
        or      a
        jp      z,.nonote
        cp      97
        jp      nz,.on
        ld      (ix+C_ON),0             ; a note off
        jp      .nonote
.on:    ld      c,a
        ld      a,(ay_cell+3)
        cp      3
        jp      nz,.start
        ld      a,(ix+C_ON)
        or      a
        jp      z,.start
        ld      l,c                     ; portamento to the note: the goal moves, nothing starts
        ld      h,0
        add     hl,hl
        add     hl,hl
        add     hl,hl
        add     hl,hl
        ld      (ix+C_TARGET),l
        ld      (ix+C_TARGET+1),h
        ld      (ix+C_HASTGT),1
        jp      .nonote
.start: ld      l,c
        ld      h,0
        add     hl,hl
        add     hl,hl
        add     hl,hl
        add     hl,hl
        ld      (ix+C_BASE),l
        ld      (ix+C_BASE+1),h
        xor     a
        ld      (ix+C_ON),1
        ld      (ix+C_SLIDE),a
        ld      (ix+C_SLIDE+1),a
        ld      (ix+C_HASTGT),a
        ld      (ix+C_POS),a
        ld      (ix+C_POS+1),a
        ld      (ix+C_POS+2),a
        ld      (ix+C_POS+3),a
        ld      (ix+C_POS+4),a
        ld      (ix+C_VPOS),a
        ld      (ix+C_NFX),255
        ld      (ix+C_TRIG),1
.nonote:
        ld      a,(ay_cell+4)           ; the effect
        ld      c,a                     ; C = parameter
        rrca
        rrca
        rrca
        rrca
        and     15
        ld      d,a                     ; D = x
        ld      a,c
        and     15
        ld      e,a                     ; E = y
        ld      a,(ay_cell+3)
        cp      3
        jp      nz,.not3
        ld      a,c
        or      a
        jp      z,.done
        ld      (ix+C_PORTA),a
        jp      .done
.not3:  cp      4
        jp      nz,.not4
        ld      a,d
        or      a
        jp      z,.v1
        ld      (ix+C_VSPD),a
.v1:    ld      a,e
        or      a
        jp      z,.done
        ld      (ix+C_VDEP),a
        jp      .done
.not4:  cp      9
        jp      nz,.not9
        ld      a,c
        and     31
        ld      (ix+C_NFX),a
        jp      .done
.not9:  cp      $B
        jp      nz,.notB
        ld      a,c
        ld      (ay_jump),a
        ld      hl,ay_flags
        set     0,(hl)
        jp      .done
.notB:  cp      $C
        jp      nz,.notC
        ld      a,c
        cp      16
        jp      c,.cv
        ld      a,15
.cv:    ld      (ix+C_VOL),a
        jp      .done
.notC:  cp      $D
        jp      nz,.notD
        ld      a,c
        ld      (ay_break),a
        ld      hl,ay_flags
        set     1,(hl)
        jp      .done
.notD:  cp      $E
        jp      nz,.notE
        ld      a,d
        cp      $C
        jp      nz,.done
        ld      a,e
        or      a
        jp      nz,.cut
        ld      (ix+C_ON),0             ; ECx with x = 0: cut at once
        jp      .done
.cut:   ld      (ix+C_CUT),a
        jp      .done
.notE:  cp      $F
        jp      nz,.done
        ld      a,c
        or      a
        jp      z,.done
        ld      (ay_speed),a
.done:  ret

; ------------------------------------------------------------------------------------------------------------
; What a channel's effect does on each tick of the row.
; ------------------------------------------------------------------------------------------------------------
ay_effects:
        ld      a,(ix+C_DELAY)
        or      a
        jp      z,.nodelay
        ld      b,a
        ld      a,(ay_tick)
        cp      b
        jp      nz,.nodelay
        ld      (ix+C_DELAY),0
        ld      a,(ix+C_DNOTE)
        ld      (ay_cell),a
        ld      a,(ix+C_DINST)
        ld      (ay_cell+1),a
        ld      a,(ix+C_DVOL)
        ld      (ay_cell+2),a
        xor     a
        ld      (ay_cell+3),a
        ld      (ay_cell+4),a
        call    ay_apply
.nodelay:
        ld      a,(ix+C_CUT)
        or      a
        jp      z,.nocut
        ld      b,a
        ld      a,(ay_tick)
        cp      b
        jp      nz,.nocut
        ld      (ix+C_ON),0
.nocut: ld      a,(ay_tick)
        or      a
        jp      z,.vib                  ; the row's first tick has none of the slides
        ld      a,(ix+C_EFF)
        dec     a
        jp      z,.up
        dec     a
        jp      z,.down
        dec     a
        jp      z,.porta
        dec     a
        jp      z,.vibstep
        sub     6
        jp      z,.volslide
        jp      .vib
.up:    ld      l,(ix+C_SLIDE)
        ld      h,(ix+C_SLIDE+1)
        ld      e,(ix+C_PAR)
        ld      d,0
        add     hl,de
        bit     7,h
        jp      nz,.slide
        push    hl
        ld      de,16385
        or      a
        sbc     hl,de
        pop     hl
        jp      c,.slide
        ld      hl,16384
        jp      .slide
.down:  ld      l,(ix+C_SLIDE)
        ld      h,(ix+C_SLIDE+1)
        ld      e,(ix+C_PAR)
        ld      d,0
        or      a
        sbc     hl,de
        ld      a,h
        sub     $80
        cp      $40
        jp      nc,.slide
        ld      hl,-16384
.slide: ld      (ix+C_SLIDE),l
        ld      (ix+C_SLIDE+1),h
        jp      .vib
.porta: ld      a,(ix+C_HASTGT)
        or      a
        jp      z,.vib
        ld      l,(ix+C_BASE)           ; now = base + slide
        ld      h,(ix+C_BASE+1)
        ld      e,(ix+C_SLIDE)
        ld      d,(ix+C_SLIDE+1)
        add     hl,de
        ld      e,(ix+C_TARGET)
        ld      d,(ix+C_TARGET+1)
        call    ay_slt                  ; carry: now < target
        ld      c,(ix+C_PORTA)
        ld      b,0
        jp      nc,.pdown
        add     hl,bc                   ; up by the rate, but no further than the goal
        call    ay_slt
        jp      c,.pnew
        ld      h,d
        ld      l,e
        jp      .pnew
.pdown: or      a
        sbc     hl,bc                   ; down by the rate, but no further than the goal
        call    ay_slt
        jp      nc,.pnew
        ld      h,d
        ld      l,e
.pnew:  push    hl                      ; HL = the new pitch, DE = the goal
        or      a
        sbc     hl,de
        pop     hl
        jp      nz,.pslide
        ld      (ix+C_BASE),e           ; arrived: the goal is the pitch now, with no slide
        ld      (ix+C_BASE+1),d
        xor     a
        ld      (ix+C_SLIDE),a
        ld      (ix+C_SLIDE+1),a
        ld      (ix+C_HASTGT),a
        jp      .vib
.pslide:
        ld      c,(ix+C_BASE)
        ld      b,(ix+C_BASE+1)
        or      a
        sbc     hl,bc                   ; slide = new - base
        ld      (ix+C_SLIDE),l
        ld      (ix+C_SLIDE+1),h
        jp      .vib
.vibstep:
        ld      a,(ix+C_VPOS)
        add     a,(ix+C_VSPD)
        ld      (ix+C_VPOS),a
        jp      .vib
.volslide:
        ld      a,(ix+C_PAR)
        rrca
        rrca
        rrca
        rrca
        and     15
        add     a,(ix+C_VOL)
        ld      b,a
        ld      a,(ix+C_PAR)
        and     15
        ld      c,a
        ld      a,b
        sub     c
        jp      nc,.vs1                 ; below 0 is 0
        xor     a
.vs1:   cp      16
        jp      c,.vs2
        ld      a,15
.vs2:   ld      (ix+C_VOL),a
.vib:   ld      a,(ix+C_EFF)
        cp      4
        jp      z,.dovib
        ld      (ix+C_VIB),0
        ret
.dovib: ld      a,(ix+C_VPOS)           ; round(sin(pos * 2 pi / 64) * depth), from a quarter of the wave
        and     63
        ld      b,a
        and     31
        cp      17
        jp      c,.q
        ld      c,a
        ld      a,32
        sub     c
.q:     ld      c,a                     ; 0 to 16
        ld      a,(ix+C_VDEP)
        ld      l,a
        ld      h,0
        add     hl,hl
        add     hl,hl
        add     hl,hl
        add     hl,hl
        ld      e,a
        ld      d,0
        add     hl,de                   ; depth * 17
        ld      e,c
        add     hl,de
        ld      de,ay_vibtab
        add     hl,de
        ld      a,(hl)
        bit     5,b
        jp      z,.pos
        neg
.pos:   ld      (ix+C_VIB),a
        ret

; Carry if HL < DE, both signed. Keeps HL and DE.
ay_slt:
        push    hl
        push    de
        ld      a,h
        xor     $80
        ld      h,a
        ld      a,d
        xor     $80
        ld      d,a
        or      a
        sbc     hl,de
        pop     de
        pop     hl
        ret

; ------------------------------------------------------------------------------------------------------------
; One value of an instrument's table, and the table a step on. IX = the channel, B = the table (0 volume,
; 1 arpeggio, 2 pitch, 3 mix, 4 noise) -> A = the value (signed). Only for a table the instrument has (C_TMASK says
; so): ay_voice uses the default of one it hasn't.
; ------------------------------------------------------------------------------------------------------------
ay_step:
        ld      l,(ix+C_INST)
        ld      h,(ix+C_INST+1)
        ld      a,b
        add     a,a
        add     a,4
        ld      e,a
        ld      d,0
        add     hl,de
        ld      e,(hl)
        inc     hl
        ld      d,(hl)                  ; DE = the table (it has one: C_TMASK says so)
        push    ix                      ; HL = where this table's position is kept
        pop     hl
        ld      c,b
        ld      b,0
        add     hl,bc
        ld      c,C_POS
        add     hl,bc
        ld      a,(hl)
        push    hl                      ; (kept for the new position)
        ld      c,a                     ; C = the position
        ex      de,hl                   ; HL = the table: length, loop start, loop end, then the values
        push    hl
        ld      a,(hl)                  ; the step: the position, or the last if another instrument's longer position is kept
        dec     a
        cp      c
        jp      c,.idx
        ld      a,c
.idx:   add     a,3
        add     a,l
        ld      l,a
        jp      nc,.nc
        inc     h
.nc:    ld      a,(hl)
        ld      (ay_tmp),a              ; the value
        pop     hl
        ld      b,(hl)                  ; length
        inc     hl
        ld      d,(hl)                  ; loop start
        inc     hl
        ld      e,(hl)                  ; loop end (0: no loop)
        ld      a,c
        inc     a
        ld      l,a                     ; L = the next position
        ld      a,e
        or      a
        jp      z,.noloop
        ld      a,c
        cp      e
        jp      nc,.noloop              ; past the loop's end already
        ld      a,l
        cp      e
        jp      c,.noloop               ; the loop's end isn't reached
        ld      l,d                     ; round the loop
        jp      .store
.noloop:
        ld      a,b
        dec     a
        cp      l
        jp      nc,.store               ; held on the last step
        ld      l,a
.store: pop     de
        ld      a,l
        ld      (de),a
        ld      a,(ay_tmp)
        ret
; ------------------------------------------------------------------------------------------------------------
; The tone divider of a pitch: HL = the pitch in fine units (signed) -> HL = 1 to 4095, as replay::divider.
; The divider is round(c * 2^(-pitch / 192)); the table holds c * 2^(-r / 192) for r = 0 to 191 with 11 bits of
; fraction in three bytes, and the octaves (pitch div 192) are shifts.
; ------------------------------------------------------------------------------------------------------------
ay_divider:
        bit     7,h
        jp      nz,.low
        ld      de,192*13
        or      a
        sbc     hl,de
        add     hl,de
        jp      nc,.one                 ; 13 octaves or more: 1
        ld      b,0
        ld      de,192
.oct:   or      a
        sbc     hl,de
        jp      c,.done
        inc     b
        jp      .oct
.done:  add     hl,de                   ; HL = pitch mod 192, B = the octave
        ld      d,h
        ld      e,l
        add     hl,hl
        add     hl,de                   ; x 3
        ld      de,ay_divtab
        add     hl,de
        ld      e,(hl)
        inc     hl
        ld      d,(hl)
        inc     hl
        ld      h,(hl)                  ; the value is H D E: take its top 16 bits, H D
        ld      l,d
        inc     b
        inc     b
.shift: srl     h
        rr      l
        djnz    .shift                  ; value >> (10 + octave)
        inc     hl
        srl     h
        rr      l                       ; rounded
        ld      a,h
        cp      $10
        jp      nc,.low
        or      l
        ret     nz
.one:   ld      hl,1
        ret
.low:   ld      hl,4095
        ret

; ------------------------------------------------------------------------------------------------------------
; The registers: A = the register, E = its value, IY = this chip's shadow. Written if it changed (or if ay_force).
; ------------------------------------------------------------------------------------------------------------
ay_put:
        ld      d,a
        ld      c,a
        ld      b,0
        push    iy
        pop     hl
        add     hl,bc
        ld      a,(ay_force)
        or      a
        jp      nz,.w
        ld      a,(hl)
        cp      e
        ret     z
.w:     ld      (hl),e
        ld      bc,$FFFD
        out     (c),d
        ld      b,$BF
        out     (c),e
        ret

; Register 13 (the envelope's shape): written when a note started it (B nonzero) or when the shape is another one.
ay_put13:
        ld      a,(ay_force)
        push    af
        ld      a,b
        ld      (ay_force),a
        ld      a,13
        call    ay_put
        pop     af
        ld      (ay_force),a
        ret

; The three channels at IX, on the chip at IY, whose number is ay_unit.
ay_unit_regs:
        ld      a,(ay_units)
        cp      1
        jp      z,.sel
        ld      a,(ay_unit)
        cpl
        ld      bc,$FFFD
        out     (c),a
.sel:   ld      a,(ay_unit)
        ld      e,a
        ld      d,0
        ld      hl,ay_forces
        add     hl,de
        ld      a,(hl)
        ld      (ay_force),a
        ld      (hl),0
        xor     a
        ld      (ay_mixer),a
        ld      (ay_nset),a
        ld      (ay_eset),a
        ld      (ay_k),a
.v:     call    ay_voice
        ld      de,AY_CH_SIZE
        add     ix,de
        ld      hl,ay_k
        inc     (hl)
        ld      a,(hl)
        cp      3
        jp      nz,.v
        ld      a,(ay_mixer)
        ld      e,a
        ld      a,7
        call    ay_put
        ld      de,16
        add     iy,de
        xor     a
        ld      (ay_force),a
        ret

; One channel's sound this frame, as registers.
ay_voice:
        ld      a,(ay_k)
        ld      e,a
        ld      d,0
        ld      hl,ay_kmask
        add     hl,de
        ld      c,(hl)                  ; C: this channel's bits of the mixer (tone below 8, noise above)
        ld      a,(ix+C_ON)
        or      a
        jp      z,.off
        bit     0,(ix+C_TMASK)          ; the volume (an instrument without that table: 15)
        ld      a,15
        jp      z,.g0
        ld      b,0
        call    ay_step
.g0:
        add     a,a
        add     a,a
        add     a,a
        add     a,a
        or      (ix+C_VOL)
        ld      e,a
        ld      d,0
        ld      hl,ay_amptab
        add     hl,de
        ld      a,(hl)
        ld      (ay_amp),a
        bit     1,(ix+C_TMASK)
        ld      a,0
        jp      z,.g1
        ld      b,1
        call    ay_step                 ; the arpeggio
.g1:  ld      (ay_arp),a
        bit     2,(ix+C_TMASK)
        ld      a,0
        jp      z,.g2
        ld      b,2
        call    ay_step                 ; the pitch
.g2:  ld      (ay_ptab),a
        bit     3,(ix+C_TMASK)
        ld      a,1
        jp      z,.g3
        ld      b,3
        call    ay_step                 ; tone and noise
.g3:  ld      (ay_mixv),a
        bit     4,(ix+C_TMASK)
        ld      a,15
        jp      z,.g4
        ld      b,4
        call    ay_step                 ; the noise's period
.g4:  ld      (ay_noisev),a
        ld      a,(ix+C_NFX)
        cp      255
        jp      z,.nonfx
        ld      (ay_noisev),a           ; this note's own (9xx)
.nonfx: ld      a,(ix+C_EFF)            ; an arpeggio effect: 0xy cycles 0, x, y on the ticks
        or      a
        jp      nz,.noarp
        ld      a,(ix+C_PAR)
        or      a
        jp      z,.noarp
        ld      b,a
        ld      a,(ay_t3)
        or      a
        jp      z,.noarp
        dec     a
        ld      a,b
        jp      z,.ax
        and     15
        jp      .ay
.ax:    rrca
        rrca
        rrca
        rrca
        and     15
.ay:    ld      hl,ay_arp
        add     a,(hl)
        ld      (hl),a
.noarp: ld      l,(ix+C_BASE)           ; pitch = base + slide + vibrato + arpeggio * 16 + the pitch table
        ld      h,(ix+C_BASE+1)
        ld      e,(ix+C_SLIDE)
        ld      d,(ix+C_SLIDE+1)
        add     hl,de
        ld      a,(ix+C_VIB)
        call    ay_addsigned
        ld      a,(ay_ptab)
        call    ay_addsigned
        ld      a,(ay_arp)
        ld      e,a
        rla
        sbc     a,a
        ld      d,a
        sla     e
        rl      d
        sla     e
        rl      d
        sla     e
        rl      d
        sla     e
        rl      d
        add     hl,de
        ld      (ay_pitch),hl
        ld      a,(ay_k)                ; this channel's mixer bits again (the steps used the registers)
        ld      e,a
        ld      d,0
        ld      hl,ay_kmask
        add     hl,de
        ld      c,(hl)
        ld      a,(ay_amp)              ; the mixer's bits: off for a tone or noise that isn't there
        or      a
        jp      nz,.audible
        ld      a,(ay_mixer)
        or      c
        ld      (ay_mixer),a
        jp      .tone
.audible:
        ld      a,(ay_mixv)
        and     1
        jp      nz,.ton
        ld      a,(ay_mixer)
        ld      b,a
        ld      a,c
        and     7
        or      b
        ld      (ay_mixer),a
.ton:   ld      a,(ay_mixv)
        and     2
        jp      nz,.noi
        ld      a,(ay_mixer)
        ld      b,a
        ld      a,c
        and     $38
        or      b
        ld      (ay_mixer),a
        jp      .tone
.noi:   ld      a,(ay_nset)             ; the first voice with noise sets the chip's one noise period
        or      a
        jp      nz,.tone
        inc     a
        ld      (ay_nset),a
        ld      a,(ay_noisev)
        and     31
        ld      e,a
        ld      a,6
        call    ay_put
.tone:  ld      a,(ay_force)            ; the same pitch as the last frame: the divider is in the registers already
        or      a
        jp      nz,.calc
        ld      hl,(ay_pitch)
        ld      e,(ix+C_LPITCH)
        ld      d,(ix+C_LPITCH+1)
        or      a
        sbc     hl,de
        jp      nz,.calc
        ld      a,(ix+C_LDIV)
        or      (ix+C_LDIV+1)
        jp      nz,.vol
.calc:  ld      hl,(ay_pitch)
        ld      (ix+C_LPITCH),l
        ld      (ix+C_LPITCH+1),h
        call    ay_divider
        ld      (ix+C_LDIV),l
        ld      (ix+C_LDIV+1),h
        push    hl
        ld      e,l
        ld      a,(ay_k)                ; the tone's register: 2 x the channel
        add     a,a
        call    ay_put
        pop     hl
        ld      e,h
        ld      a,(ay_k)
        add     a,a
        inc     a
        call    ay_put
.vol:   ld      a,(ay_k)                ; the volume register: the envelope's bit if the instrument has one
        add     a,8
        ld      c,a
        ld      a,(ay_amp)
        or      a
        jp      z,.quiet
        ld      l,(ix+C_INST)
        ld      h,(ix+C_INST+1)
        ld      a,h
        or      l
        jp      z,.plain
        bit     0,(hl)
        jp      z,.plain
        ld      e,$10                   ; the envelope sounds
        ld      a,c
        call    ay_put
        ld      a,(ay_eset)             ; the first such voice sets the chip's one envelope
        or      a
        jp      nz,.done
        inc     a
        ld      (ay_eset),a
        ld      l,(ix+C_INST)
        ld      h,(ix+C_INST+1)
        inc     hl
        ld      a,(hl)                  ; shape
        and     15
        ld      (ay_tmp),a
        inc     hl
        ld      e,(hl)                  ; the value
        inc     hl
        ld      d,(hl)
        dec     hl
        dec     hl
        dec     hl
        bit     1,(hl)                  ; the flags: raw?
        jp      z,.relative
        ld      a,d                     ; the period itself, 1 or more
        bit     7,a
        jp      nz,.rawone
        or      e
        jp      nz,.rawset
.rawone:
        ld      de,1
.rawset:
        push    de
        jp      .period
.relative:
        ex      de,hl                   ; HL = the value (notes): pitch + value * 16
        add     hl,hl
        add     hl,hl
        add     hl,hl
        add     hl,hl
        ld      de,(ay_pitch)
        add     hl,de
        call    ay_divider
        srl     h
        rr      l
        srl     h
        rr      l
        srl     h
        rr      l
        srl     h
        rr      l
        ld      a,h
        or      l
        jp      nz,.rel1
        inc     l
.rel1:  push    hl
.period:
        pop     hl
        push    hl
        ld      e,l
        ld      a,11
        call    ay_put
        pop     hl
        ld      e,h
        ld      a,12
        call    ay_put
        ld      e,(ix+C_TRIG)
        ld      a,(ay_tmp)
        ld      b,e                     ; B = started by this note
        ld      e,a
        call    ay_put13
        jp      .done
.plain: ld      a,(ay_amp)
        ld      e,a
        ld      a,c
        call    ay_put
        jp      .done
.quiet: ld      e,0
        ld      a,c
        call    ay_put
.done:  ld      (ix+C_TRIG),0
        ret
.off:   ld      a,(ay_mixer)            ; a channel that isn't sounding
        or      c
        ld      (ay_mixer),a
        ld      a,(ay_k)
        add     a,8
        ld      e,0
        call    ay_put
        ld      (ix+C_TRIG),0
        ret

ay_addsigned:                           ; HL = HL + A (signed byte)
        ld      e,a
        rla
        sbc     a,a
        ld      d,a
        add     hl,de
        ret

ay_kmask:
        db      $09,$12,$24             ; channel A: tone bit 0 and noise bit 3, B: 1 and 4, C: 2 and 5
