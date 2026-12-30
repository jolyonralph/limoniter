# bootblock.py CODE DISK.adf : the code after "DOS" and its flags, the root block's number, and the checksum over both blocks. CC0.
import struct, sys
code = open(sys.argv[1], 'rb').read()
disk = bytearray(open(sys.argv[2], 'rb').read())
block = bytearray(disk[:4] + bytes(4) + struct.pack('>I', len(disk) // 1024) + code)
block += bytes(1024 - len(block))
total = 0
for (word,) in struct.iter_unpack('>I', block):
    total += word
    total = (total & 0xffffffff) + (total >> 32)
block[4:8] = struct.pack('>I', ~total & 0xffffffff)
disk[:1024] = block
open(sys.argv[2], 'wb').write(disk)
