\ BeebAsm. ch19_game.asm: STARDROP, a small whole game for the BBC Micro, the Master and the Electron.
\ Catch the stars in your basket, and let the rocks go by. Z and X move it (or a joystick, on a machine that has
\ one: start with its fire button). ESCAPE ends it. Chapter 19, A small whole game. CC0.
; machine: bbc

INCLUDE "acorn.asm"

screen  = &5800                         \ mode 5: 160 points across, 4 to a byte
objects = 4
basket_line = 232
catch_line  = basket_line - 8           \ something this low touches the basket
first_line  = 16                        \ the score has the two rows above

star = 0 : rock = 1 : basket_left = 2 : basket_right = 3

\ Page zero: &70 to &8F is ours
addr    = &70
shape   = &72                           \ where in the shapes we are
count   = &73
thing   = &74                           \ the object being dealt with
random  = &75                           \ 2 bytes
basket  = &77                           \ the basket's column, 0 to 36
lives   = &78
score   = &79                           \ 2 bytes, decimal, in tens
speed   = &7B                           \ how far they fall a frame: 256ths of a line, and lines
text    = &7D
stick   = &7F                           \ not 0 if the joystick started the game
column  = &80                           \ 4 bytes: each object's column
line    = &84                           \ 4 bytes: its line
part    = &88                           \ 4 bytes: 256ths of a line
kind    = &8C                           \ 4 bytes: a star or a rock

ORG &1900
GUARD screen

.start
  LDX #LO(time) : LDY #HI(time)
  LDA #1 : JSR osword                   \ the clock is as good a place as any for chance to start
  LDA time : STA random
  LDA time + 1 : ORA #1 : STA random + 1        \ but never all zeros

\ ---- the title ----
.title
  LDX #LO(title_text) : LDY #HI(title_text) : JSR print
  LDA best + 1 : LDX best : JSR print_number
.title_wait
  JSR chance                            \ how long you take makes every game different
  LDA #19 : JSR osbyte
  BIT escape : BMI quit
  LDX #key_space : JSR pressed
  LDA #0 : BCS chosen                   \ SPACE: play with the keys
  LDA #128 : LDX #0 : JSR osbyte        \ or the fire button: with the joystick
  TXA : AND #1 : BEQ title_wait
.chosen
  STA stick
  JMP new_game
.quit
  LDA #126 : JSR osbyte
  LDA #21 : LDX #0 : JSR osbyte         \ forget the keys pressed while playing
  LDA #22 : JSR oswrch
  LDA #7 : JMP oswrch

\ ---- a new game ----
.new_game
  LDX #LO(game_text) : LDY #HI(game_text) : JSR print
  LDA #3 : STA lives
  LDA #0 : STA score : STA score + 1
  STA speed
  LDA #1 : STA speed + 1
  LDA #18 : STA basket
  JSR show_score : JSR show_lives
  LDX #objects - 1
.place
  JSR new_object
  LDA start_lines,X : STA line,X        \ the first ones start at different heights
  STX thing : JSR draw_object : LDX thing
  DEX : BPL place
  JSR draw_basket

\ ---- a frame ----
.frame
  LDA #19 : JSR osbyte
  BIT escape : BMI quit
  LDX #objects - 1
.object
  STX thing
  JSR draw_object                       \ away from where it was
  LDX thing
  LDA part,X : CLC : ADC speed : STA part,X
  LDA line,X : ADC speed + 1 : STA line,X
  CMP #catch_line : BCC falling
  JSR near_basket : BCS caught
  LDX thing
  LDA line,X : CMP #basket_line : BCC falling
  BCS gone                              \ missed, and there's no harm in that
.caught
  LDX thing
  LDA kind,X : BNE hit
  JSR catch_star
  JMP gone
.hit
  JSR lose_life
.gone
  LDX thing : JSR new_object
.falling
  LDX thing : JSR draw_object
  LDX thing : DEX : BPL object

  JSR draw_basket                       \ the same for the basket
  JSR move_basket
  JSR draw_basket
  LDA lives : BNE frame

\ ---- the game's over ----
  LDA score + 1 : CMP best + 1 : BCC not_best : BNE new_best
  LDA score : CMP best : BCC not_best
.new_best
  LDA score : STA best
  LDA score + 1 : STA best + 1
.not_best
  LDX #LO(over_text) : LDY #HI(over_text) : JSR print
  LDX #100
.pause
  TXA : PHA
  LDA #19 : JSR osbyte
  PLA : TAX : DEX : BNE pause
  JMP title

\ ---- the objects ----

\ C set if object X is over the basket. It's two bytes across, and the basket four.
.near_basket
  LDA column,X : CLC : ADC #1
  CMP basket : BCC not_near             \ its right-hand byte is left of the basket
  LDA basket : CLC : ADC #3
  CMP column,X                          \ C is clear if the basket ends before it starts
.not_near
  RTS

\ Object X starts again at the top. Keeps X.
.new_object
  LDA #first_line : STA line,X
  LDA #0 : STA part,X
  JSR chance
  AND #31 : CLC : ADC #4 : STA column,X
  JSR chance
  CMP #&60                              \ 96 times in 256 it's a rock
  LDA #star : BCS is_star
  LDA #rock
.is_star
  STA kind,X
  RTS

.draw_object
  LDY line,X
  LDA kind,X : PHA
  LDA column,X : TAX
  PLA : JMP sprite

.catch_star
  SED                                   \ decimal, so that the score is easy to print
  LDA score : CLC : ADC #1 : STA score
  LDA score + 1 : ADC #0 : STA score + 1
  CLD
  LDA speed + 1 : CMP #4 : BCS fast_enough
  LDA speed : CLC : ADC #16 : STA speed         \ a sixteenth of a line faster each time
  BCC fast_enough
  INC speed + 1
.fast_enough
  LDA score : AND #15 : ASL A : ASL A : ADC #100        \ higher notes as the tens go up
  STA catch_sound + 4
  LDX #LO(catch_sound) : LDY #HI(catch_sound)
  LDA #7 : JSR osword
  JMP show_score

.lose_life
  DEC lives
  LDX #LO(hit_sound) : LDY #HI(hit_sound)
  LDA #7 : JSR osword
  JMP show_lives

\ ---- the basket ----

.draw_basket
  LDA #basket_left : LDX basket : LDY #basket_line : JSR sprite
  LDA #basket_right : LDX basket : INX : INX : LDY #basket_line
  JMP sprite

.move_basket
  LDA stick : BNE by_stick
  LDX #key_z : JSR pressed : BCS left
  LDX #key_x : JSR pressed : BCS right
  RTS
.by_stick
  LDA #128 : LDX #1 : JSR osbyte        \ 255 is the left
  CPY #&C0 : BCS left
  CPY #&40 : BCC right
  RTS
.left
  LDA basket : BEQ moved
  DEC basket
  RTS
.right
  LDA basket : CMP #36 : BEQ moved
  INC basket
.moved
  RTS

\ C set if the key with negative INKEY number X is down.
.pressed
  LDA #129 : LDY #&FF : JSR osbyte
  CPX #&FF
  RTS

\ ---- drawing ----

\ EORs shape A at column X (of 40) and line Y: 2 bytes across, 8 lines.
.sprite
  ASL A : ASL A : ASL A : ASL A : STA shape     \ 16 bytes each
  TXA : ASL A : ASL A : ASL A : STA addr        \ 8 bytes a column, which can be more than 255
  LDA #0 : ROL A : STA addr + 1
  TYA : PHA
  LSR A : LSR A : LSR A : TAY
  LDA row_lo,Y : CLC : ADC addr : STA addr
  LDA row_hi,Y : ADC addr + 1 : STA addr + 1
  PLA : AND #7 : ORA addr : STA addr
  LDA #8 : STA count
  LDX shape
.sprite_line
  LDY #0
  LDA shapes,X : EOR (addr),Y : STA (addr),Y
  LDY #8
  LDA shapes + 1,X : EOR (addr),Y : STA (addr),Y
  INX : INX
  LDA addr : AND #7 : CMP #7 : BEQ next_row
  INC addr
  DEC count : BNE sprite_line
  RTS
.next_row
  LDA addr : CLC : ADC #LO(320 - 7) : STA addr  \ the last line of a row: on to the first of the next
  LDA addr + 1 : ADC #HI(320 - 7) : STA addr + 1
  DEC count : BNE sprite_line
  RTS

.show_score
  LDA #31 : JSR oswrch : LDA #0 : JSR oswrch : JSR oswrch
  LDA score + 1 : LDX score
\ Prints the decimal number whose top two digits are in A and bottom two in X, times ten.
.print_number
  JSR two_digits
  TXA : JSR two_digits
  LDA #'0' : JMP oswrch                 \ it's kept in tens
.two_digits
  PHA
  LSR A : LSR A : LSR A : LSR A
  ORA #'0' : JSR oswrch
  PLA
  AND #15 : ORA #'0' : JMP oswrch

.show_lives
  LDA #31 : JSR oswrch : LDA #19 : JSR oswrch : LDA #0 : JSR oswrch
  LDA lives : ORA #'0' : JMP oswrch

\ Sends the text at YX to the screen, up to an &FF.
.print
  STX text : STY text + 1
  LDY #0
.print_char
  LDA (text),Y : CMP #&FF : BEQ printed
  JSR oswrch : INY : BNE print_char
.printed
  RTS

\ ---- chance ----

\ A number from 0 to 255 in A: a shift register of 16 bits, eight steps at a time. Keeps X.
.chance
  LDY #8
.chance_bit
  ASL random : ROL random + 1
  BCC no_tap
  LDA random : EOR #&2D : STA random
.no_tap
  DEY : BNE chance_bit
  LDA random
  RTS

\ ---- what doesn't change ----

.start_lines EQUB 16, 70, 124, 178
.catch_sound EQUW &11, &FFF4, 0, 2      \ channel 1 at once, loudness -12
.hit_sound   EQUW &10, &FFF1, 6, 8      \ the noise channel, as loud as it goes
.best EQUW &0010                        \ 100, to start with
.time SKIP 5

.title_text
  EQUB 22, 5
  EQUB 23, 1, 0, 0, 0, 0, 0, 0, 0, 0
  EQUB 17, 2, 31, 6, 6 : EQUS "STARDROP"
  EQUB 17, 3, 31, 2, 11 : EQUS "Catch the stars,"
  EQUB 31, 2, 13 : EQUS "not the rocks."
  EQUB 17, 1, 31, 4, 18 : EQUS "Z left X right"
  EQUB 31, 3, 20 : EQUS "SPACE to start"
  EQUB 17, 3, 31, 5, 26 : EQUS "BEST "
  EQUB &FF
.game_text
  EQUB 12
  EQUB 17, 3, 31, 13, 0 : EQUS "LIVES"
  EQUB 17, 1, 31, 0, 30
  EQUS "===================="
  EQUB 17, 3
  EQUB &FF
.over_text
  EQUB 17, 2, 31, 5, 14 : EQUS "GAME  OVER"
  EQUB 17, 3
  EQUB &FF

\ Shapes: eight lines of eight points, each line two bytes. Colour 2 (yellow) has its bits in the top half of a
\ byte, colour 1 (red) in the bottom half, and colour 3 (white) in both.
MACRO YELLOW points
  EQUB points AND &F0, (points AND 15) * 16
ENDMACRO
MACRO RED points
  EQUB points DIV 16, points AND 15
ENDMACRO
MACRO WHITE points
  EQUB (points AND &F0) + points DIV 16, (points AND 15) * 17
ENDMACRO
.shapes
  YELLOW %00011000
  YELLOW %00011000
  YELLOW %11111111
  YELLOW %01111110
  YELLOW %00111100
  YELLOW %01111110
  YELLOW %01100110
  YELLOW %11000011

  RED %00111100
  RED %01111110
  RED %11101111
  RED %11111111
  RED %11111101
  RED %10111111
  RED %01111110
  RED %00111000

  WHITE %11000000
  WHITE %11000000
  WHITE %11010101
  WHITE %11101010
  WHITE %01110101
  WHITE %01101010
  WHITE %00110101
  WHITE %00011111

  WHITE %00000011
  WHITE %00000011
  WHITE %01010111
  WHITE %10101011
  WHITE %01011110
  WHITE %10100110
  WHITE %01011100
  WHITE %11111000

.row_lo
FOR n, 0, 31
  EQUB LO(screen + n * 320)
NEXT
.row_hi
FOR n, 0, 31
  EQUB HI(screen + n * 320)
NEXT
.end

SAVE "STARDRP", start, end
