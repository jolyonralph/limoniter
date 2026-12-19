\ BeebAsm. ch16_shadow.asm: two whole screens, one shown while the other is drawn, with the Master's shadow memory.
\ BBC Master. Chapter 16, The Master. CC0.
; machine: bbc

INCLUDE "acorn.asm"

CPU 1                                   \ the Master has a 65C12

screen = &3000                          \ mode 1: 20K, in main memory and in shadow memory
addr   = &70
place  = &72                            \ the row the box is on
hidden = &73                            \ which screen we're drawing: 0 main, 1 shadow
wait   = &74
was    = &75                            \ where the box was on each of the two (2 bytes)
colour = &77

ORG &1900
GUARD screen
.start
  LDA #22 : JSR oswrch
  LDA #129 : JSR oswrch                 \ mode 1 with its screen in shadow memory, which the MOS clears
  LDX #cursor_end - cursor - 1
.text
  LDA cursor,X : JSR oswrch : DEX : BPL text
  LDX #0 : JSR select : JSR clear       \ and we clear main memory's
  STZ place : STZ was : STZ was + 1
  STZ hidden
.frame
  LDX hidden : JSR select               \ the 6502 sees the hidden one at &3000
  LDX hidden : LDY was,X
  LDA #0 : JSR box                      \ take its box away, which is two pictures old
  LDY place
  LDX hidden : STY was,X
  LDA #&FF : JSR box
  LDA #19 : JSR osbyte
  LDX hidden : INX                      \ OSBYTE 113: 1 shows main memory, 2 shadow
  LDA #113 : LDY #0 : JSR osbyte
  LDA hidden : EOR #1 : STA hidden
  LDA place : INC A : CMP #25 : BCC place_ok
  LDA #0
.place_ok
  STA place
  BIT escape : BPL frame
  LDX #0 : JSR select                   \ main memory back, before the MOS wants it
  LDA #126 : JSR osbyte
  LDA #22 : JSR oswrch
  LDA #7 : JMP oswrch

\ X = 0: the 6502 sees main memory at &3000 to &7FFF; 1: shadow memory.
.select
  LDA #108 : LDY #0 : JMP osbyte

\ Fills 7 rows from row Y, all the way across, with A: 4,480 bytes.
.box
  STA colour
  TYA : ASL A : TAY
  LDA rows,Y : STA addr
  LDA rows + 1,Y : STA addr + 1
  LDX #17 : LDY #0
  LDA colour
.box_page
  STA (addr),Y : INY : BNE box_page
  INC addr + 1 : DEX : BNE box_page
.box_rest
  STA (addr),Y : INY : BPL box_rest     \ and half a page
  RTS

.clear
  STZ addr : LDA #HI(screen) : STA addr + 1
  LDA #0 : TAY
.clear_page
  STA (addr),Y : INY : BNE clear_page
  INC addr + 1 : BPL clear_page
  RTS

.rows
FOR n, 0, 25
  EQUW screen + n * 640
NEXT
.cursor                                 \ backwards: VDU 23,1,0;0;0;0;
  EQUB 0, 0, 0, 0, 0, 0, 0, 0, 1, 23
.cursor_end
.end

SAVE "SHADOW", start, end
