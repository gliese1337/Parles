#include <stdio.h>
const char *zlibVersion(void); unsigned long crc32(unsigned long, const unsigned char*, unsigned);
int main(){ printf("zlib %s crc %lx\n", zlibVersion(), crc32(0,(const unsigned char*)"abc",3)); return 0; }
