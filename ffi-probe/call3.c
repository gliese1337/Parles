#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
#define R long,long,long,long,long,long,double,double,double,double,double,double,double,double
typedef long   (*ci)(R,...);
typedef double (*cd)(R,...);
static long bits(double d){ long w; memcpy(&w,&d,8); return w; }
int main(){
  void *l=dlopen("./libprobe3.so",RTLD_NOW), *g=dlopen(NULL,RTLD_NOW); double z=0;
  printf("nine      %g (want 117)\n",((cd)dlsym(l,"nine"))(0L,0L,0L,0L,0L,0L,1.,2.,3.,4.,5.,6.,7.,8., bits(9.)));
  printf("seven     %ld (want 70)\n",((ci)dlsym(l,"seven"))(1L,2L,3L,4L,5L,6L,z,z,z,z,z,z,z,z, 7L));
  /* registers: a..f, p..w ; stack in written order: g, h, x, y */
  printf("inter     %g (want 908757)\n",((cd)dlsym(l,"inter"))(1L,1L,1L,1L,1L,1L,1.,1.,1.,1.,1.,1.,1.,1., 7L,8L,bits(9.),bits(1.)));
  char buf[64]; long n=((ci)dlsym(g,"snprintf"))((long)buf,64L,(long)"%d %.2f %s",7L,(long)"ok",0L,2.5,z,z,z,z,z,z,z);
  printf("snprintf  %ld '%s'\n",n,buf);
  printf("narrow(-1,65535,-3) with junk above the width: %ld (want -10000+655350-3 = 645347)\n",
    (long)(int)((ci)dlsym(l,"narrow"))(0x7700000000ffL,0x770000ffffL,0x77fffffffdL,0L,0L,0L,z,z,z,z,z,z,z,z));
  return 0;}
