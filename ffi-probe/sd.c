#include <dlfcn.h>
#include <stdio.h>
int main(){ void*h=dlopen("libz.so.1",RTLD_NOW); if(!h){printf("dlopen failed: %s\n",dlerror());return 1;}
 const char*(*f)(void)=dlsym(h,"zlibVersion"); printf("zlib through dlopen in a static program: %s\n",f()); return 0; }
