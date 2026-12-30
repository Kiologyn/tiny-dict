"""Rebuild the multi-resolution tray icon using only Python's standard library."""
import struct, zlib, math

def pixel(x, y):
    a = abs(x - 16)
    if math.hypot(max(a-7, 0), max(abs(y-16)-7, 0)) > 8.7:
        return (0, 0, 0, 0)
    if (math.hypot(a, max(abs(y-13)-4, 0)) < 4.1
        or (y >= 15 and 6.4 < math.hypot(a, max(y-17, 0)) < 8.5)
        or (23 < y < 28 and a < 1)):
        return (78, 238, 199, 255) if y > 13 else (255, 255, 255, 255)
    return (23, 35, 54, 255)

def chunk(t, data):
    return struct.pack('>I',len(data))+t+data+struct.pack('>I',zlib.crc32(t+data))

def png(n):
    raw=bytearray()
    for y in range(n):
        raw.append(0)
        for x in range(n):
            samples=[pixel((x+(i+.5)/4)*32/n,(y+(j+.5)/4)*32/n) for i in range(4) for j in range(4)]
            raw.extend(sum(v)//16 for v in zip(*samples))
    return (b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR', struct.pack('>IIBBBBB',n,n,8,6,0,0,0))
            +chunk(b'IDAT',zlib.compress(raw))+chunk(b'IEND',b''))

sizes=[16,24,32,48,64,128]
header=struct.pack('<HHH',0,1,len(sizes))
body=b''
for size in sizes:
    data=png(size)
    header+=struct.pack('<BBBBHHII',size,size,0,0,1,32,len(data),6+16*len(sizes)+len(body))
    body+=data
open('mic.ico','wb').write(header+body)
