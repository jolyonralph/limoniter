\ acorn.asm: the names How To Code's examples use, for the BBC Micro, the Master and the Electron. CC0.
\ It only gives names to numbers: it puts nothing in the program.

\ The MOS's calls (chapter 4)
osfile = &FFDD
osrdch = &FFE0
osasci = &FFE3
osnewl = &FFE7
oswrch = &FFEE
osword = &FFF1
osbyte = &FFF4
oscli  = &FFF7

\ Its vectors
brkv   = &0202
irq1v  = &0204
eventv = &0220

\ What it leaves for us to look at
irq_a   = &FC                           \ A, as it was when an interrupt came
error   = &FD                           \ where an error's number and message are
escape  = &FF                           \ bit 7 is set once ESCAPE is pressed

\ The BBC Micro's hardware (chapters 6, 11 and 12)
crtc_reg     = &FE00                    \ the 6845: which register
crtc_data    = &FE01                    \ and its value
ula_control  = &FE20                    \ the video ULA
ula_palette  = &FE21
sys_portb    = &FE40                    \ the system VIA
sys_ddra     = &FE43
sys_ifr      = &FE4D
sys_ier      = &FE4E
sys_porta    = &FE4F                    \ port A without its handshake
user_t1l     = &FE64                    \ the user VIA's timer 1
user_t1h     = &FE65
user_acr     = &FE6B
user_ifr     = &FE6D
user_ier     = &FE6E

\ The Master's
acccon = &FE34

\ The Electron's ULA (chapter 17)
elk_start_lo = &FE02
elk_start_hi = &FE03
elk_counter  = &FE06
elk_control  = &FE07
elk_palette  = &FE08                    \ and the seven after it

\ Negative INKEY numbers (chapter 10): the key's internal number with every bit turned over
key_z      = &61 EOR &FF
key_x      = &42 EOR &FF
key_colon  = &48 EOR &FF
key_slash  = &68 EOR &FF
key_space  = &62 EOR &FF
key_left   = &19 EOR &FF
key_right  = &79 EOR &FF
key_up     = &39 EOR &FF
key_down   = &29 EOR &FF
