; os.i - the system's calls by name for the examples that use it, Kickstart 3.3's own among them.
;
; The AAA Programming Manual. CC0: use it for anything. The values up to 3.1's are the NDK's, which has includes of its
; own you can use in place of this.

; ---- exec.library, whose base is at 4
_LVOFindTask	equ	-294
_LVOAllocMem	equ	-198
_LVOFreeMem	equ	-210
_LVOGetMsg	equ	-372
_LVOReplyMsg	equ	-378
_LVOWaitPort	equ	-384
_LVOCloseLibrary equ	-414
_LVOOpenDevice	equ	-444
_LVOCloseDevice	equ	-450
_LVODoIO	equ	-456
_LVOSendIO	equ	-462
_LVOWaitIO	equ	-474
_LVOAbortIO	equ	-480
_LVOOpenLibrary	equ	-552
_LVOCacheClearU	equ	-636
_LVOCreateIORequest equ	-654
_LVODeleteIORequest equ	-660
_LVOCreateMsgPort equ	-666
_LVODeleteMsgPort equ	-672

; ---- dos.library
_LVODelay	equ	-198
_LVOVPrintf	equ	-954

; ---- graphics.library
_LVOText	equ	-60
_LVOWaitTOF	equ	-270
_LVOMove	equ	-240
_LVORectFill	equ	-306
_LVOSetAPen	equ	-342
_LVOSetDrMd	equ	-354
_LVOModeNotAvailable equ -798
_LVOLoadRGB32	equ	-882
_LVOSetChipRev	equ	-888
_LVOWriteChunkyPixels equ -1056
; and version 43's own
_LVOReadChunkyPixels equ -1080
_LVOWriteRGBPixels equ	-1086
_LVOReadRGBPixels equ	-1092
_LVOFillRGB	equ	-1098
_LVOLockChunky	equ	-1104
_LVOUnlockChunky equ	-1110

; ---- intuition.library
_LVOCloseScreen	equ	-66
_LVOCloseWindow	equ	-72
_LVOOpenWindowTagList equ -606
_LVOOpenScreenTagList equ -612

SA_Width	equ	$80000023
SA_Height	equ	$80000024
SA_Depth	equ	$80000025
SA_Title	equ	$80000028
SA_DisplayID	equ	$80000032
SA_ShowTitle	equ	$80000036
SA_Quiet	equ	$80000038
SA_Pens		equ	$8000003A
WA_Left		equ	$80000064
WA_Top		equ	$80000065
WA_IDCMP	equ	$8000006A
WA_Flags	equ	$8000006B
WA_CustomScreen	equ	$80000070

sc_ViewPort	equ	44
sc_RastPort	equ	84
sc_BitMap	equ	184
wd_RPort	equ	50
wd_UserPort	equ	86

IDCMP_MOUSEBUTTONS equ	8
IDCMP_VANILLAKEY equ	$200000
WFLG_QUIET	equ	$00031900	; no border, behind, active, and the menu button's ours

; What LockChunky fills in.
lc_Pixels	equ	0
lc_BytesPerRow	equ	4
lc_Width	equ	8
lc_Height	equ	12
lc_BytesPerPixel equ	16
lc_SIZE		equ	20
