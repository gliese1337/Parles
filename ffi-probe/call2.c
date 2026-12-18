#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
typedef long   (*fi)(long,long,long,long,long,long,double,double,double,double,double,double,double,double);
typedef double (*fd)(long,long,long,long,long,long,double,double,double,double,double,double,double,double);
typedef long   (*vi)(long,...);
typedef double (*vd)(long,...);
static double bits32(float f){ unsigned u; memcpy(&u,&f,4); unsigned long w=u; double d; memcpy(&d,&w,8); return d; }
static float low32(double d){ float f; memcpy(&f,&d,4); return f; }
int main(){
  void*c=dlopen("libm.so.6",RTLD_NOW), *l=dlopen("./libprobe2.so",RTLD_NOW), *g=dlopen(NULL,RTLD_NOW);
  double z=0;
  puts("-- fixed signature: 6 integers + 8 doubles");
  printf("pow(2,10)        %g\n",((fd)dlsym(c,"pow"))(0,0,0,0,0,0,2.0,10.0,z,z,z,z,z,z));
  printf("ldexp(1.5,4)     %g\n",((fd)dlsym(c,"ldexp"))(4,0,0,0,0,0,1.5,z,z,z,z,z,z,z));
  printf("mix(1,2,3,4f,5)  %g (want 1234.5)\n",((fd)dlsym(l,"mix"))(1,3,0,0,0,0,2.0,bits32(4.0f),5.0,z,z,z,z,z));
  printf("halff(5f)        %g\n",low32(((fd)dlsym(l,"halff"))(0,0,0,0,0,0,bits32(5.0f),z,z,z,z,z,z,z)));
  printf("fsum(1,2,3)      %g (want 14)\n",low32(((fd)dlsym(l,"fsum"))(0,0,0,0,0,0,bits32(1),bits32(2),bits32(3),z,z,z,z,z)));
  char buf[64]; long n=((fi)dlsym(g,"snprintf"))((long)buf,64,(long)"%d %.2f",7,0,0,2.5,z,z,z,z,z,z,z);
  printf("snprintf %%f      %ld '%s'  (variadic, not reliable by this route)\n",n,buf);
  puts("-- variadic signature");
  printf("pow(2,10)        %g\n",((vd)dlsym(c,"pow"))(0,2.0,10.0));
  printf("mix(1,2,3,4f,5)  %g (want 1234.5)\n",((vd)dlsym(l,"mix"))(1,2.0,3L,bits32(4.0f),5.0));
  printf("fsum(1,2,3)      %g (want 14)\n",low32(((vd)dlsym(l,"fsum"))(0,bits32(1),bits32(2),bits32(3))));
  n=((vi)dlsym(g,"snprintf"))((long)buf,64L,(long)"%d %.2f",7L,2.5);
  printf("snprintf %%f      %ld '%s'\n",n,buf);
  printf("nine doubles     %g (want 109: 9th is on the stack)\n",((vd)dlsym(l,"nine"))(0,1.,2.,3.,4.,5.,6.,7.,8.,9.));
  printf("seven longs      %ld (want 70: 7th is on the stack)\n",((vi)dlsym(l,"seven"))(1,2L,3L,4L,5L,6L,7L));
  return 0;}
