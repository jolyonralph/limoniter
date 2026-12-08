; ============================================================================================================
; Music: the release's chip songs, played by the AY player (src/chiptrack/asm/ayplay.asm, which follows the game's
; tables) from the frame loop's music hook. Only assembled when the game has music (MUSIC is 1).
;
; On a 48K the AY isn't there: mu_init finds that out and leaves the hook alone, so nothing plays and nothing costs.
; On a 128K it plays; on the Next (MU_NEXT is 1) it is always there, with all three of its AYs.
;
; The M key turns the music off and on. A rule's `play the music "name"` starts that song (mu_map says which song
; each of the game's names is: 255 for none). The songs are in mu_songs, a word each; mu_start is the one that starts
; with the game (255 for none).
; ============================================================================================================

        if      MUSIC

mu_init:
        ld      hl,AY_WS                ; the player's workspace and ours: not in the file, so cleared
        ld      de,AY_WS+1
        ld      bc,AY_WS_SIZE+MU_VARS_SIZE-1
        ld      (hl),0
        ldir
        ld      a,$3F                   ; what the player's shadow of the mixer holds before a song: all quiet
        ld      (AY_SHADOW+7),a
        call    mu_detect
        ret     nc
        ld      a,1
        ld      (mu_present),a
        ld      (mu_on),a
        ld      a,$C3                   ; the frame loop calls the music hook: now the player
        ld      (music_hook),a
        ld      hl,mu_frame
        ld      (music_hook+1),hl
        ld      a,(mu_start)
        cp      255
        ret     z
        ; (on to mu_play)

; A = a song's number: start it from its beginning. Keeps IX and IY, which the rules' interpreter uses.
mu_play:
        push    ix
        push    iy
        ld      b,a
        ld      a,(mu_present)
        or      a
        jr      z,.out
        ld      a,b
        add     a,a
        ld      e,a
        ld      d,0
        ld      hl,mu_songs
        add     hl,de
        ld      e,(hl)
        inc     hl
        ld      d,(hl)
        ex      de,hl
        call    ay_init
        ld      a,(mu_on)
        or      a
        call    z,ay_pause              ; the music is off: the song waits for it to come on
.out:   pop     iy
        pop     ix
        ret

; The player's frame, and the M key (B N M Symbol Shift Space is the keyboard row $7FFE; M is bit 2, 0 when down).
mu_frame:
        ld      a,$7F
        in      a,($FE)
        cpl
        and     4
        ld      b,a
        ld      a,(mu_key)
        ld      c,a
        ld      a,b
        ld      (mu_key),a
        and     a
        jr      z,.play                 ; not down
        ld      a,c
        and     a
        jr      nz,.play                ; was down already
        ld      a,(mu_on)               ; pressed now: the other way
        xor     1
        ld      (mu_on),a
        jr      z,.off
        call    ay_resume
        jr      .play
.off:   call    ay_pause
.play:  jp      ay_frame

; Carry if an AY answers: a value written to a register of it reads back (twice, with two values). The Next has
; its three.
mu_detect:
        if      MU_NEXT
        ld      bc,PORT_REG             ; TurboSound on: bit 1 of the Next's peripheral 3 register
        ld      a,NR_PERIPH3
        out     (c),a
        inc     b
        in      a,(c)
        or      2
        out     (c),a
        scf
        ret
        else
        ld      bc,$FFFD
        ld      a,2
        out     (c),a
        ld      b,$BF
        ld      a,$55
        out     (c),a
        ld      b,$FF
        in      a,(c)
        cp      $55
        jr      nz,.no
        ld      b,$BF
        ld      a,$AA
        out     (c),a
        ld      b,$FF
        in      a,(c)
        cp      $AA
        jr      nz,.no
        ld      b,$BF
        xor     a
        out     (c),a                   ; register 2 as it was
        scf
        ret
.no:    and     a
        ret
        endif

mu_present      equ     AY_WS+AY_WS_SIZE        ; 1 if an AY is there and the player is hooked in
mu_on           equ     mu_present+1            ; 1 if the music is on (the M key)
mu_key          equ     mu_on+1                 ; the M key was down at the last frame
MU_VARS_SIZE    equ     3

        endif
