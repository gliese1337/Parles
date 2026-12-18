#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
typedef long (*f6)(long,long,long,long,long,long);
typedef long (*f8)(long,long,long,long,long,long,long,long);
static long call(void*h,const char*n,long a,long b,long c,long d,long e,long f){
  void*p=dlsym(h,n); if(!p){printf("no %s\n",n);return 0;} return ((f6)p)(a,b,c,d,e,f);}
int main(){
  void*c=dlopen(NULL,RTLD_NOW), *l=dlopen("./libprobe.so",RTLD_NOW);
  long junk=0x7777777700000000L;
  printf("strlen           %ld\n",call(c,"strlen",(long)"hello",junk,junk,junk,junk,junk));
  printf("getenv HOME      %s\n",(char*)call(c,"getenv",(long)"HOME",junk,junk,junk,junk,junk));
  printf("atoi(-7) raw     %#lx\n",call(c,"atoi",(long)"-7",junk,junk,junk,junk,junk));
  printf("neg32(5) raw     %#lx\n",call(l,"neg32",5,junk,junk,junk,junk,junk));
  printf("neg32(junk|5)    %#lx\n",call(l,"neg32",junk|5,junk,junk,junk,junk,junk));
  printf("takes_int(junk|5)%#lx\n",call(l,"takes_int",junk|5,junk,junk,junk,junk,junk));
  printf("low8(0x1ff) raw  %#lx\n",call(l,"low8",0x1ff,junk,junk,junk,junk,junk));
  printf("neg16(3) raw     %#lx\n",call(l,"neg16",3,junk,junk,junk,junk,junk));
  printf("isodd(3) raw     %#lx\n",call(l,"isodd",3,junk,junk,junk,junk,junk));
  printf("sum8 via 8-arg   %ld (want 204)\n",((f8)dlsym(l,"sum8"))(1,2,3,4,5,6,7,8));
  char buf[64]; long n=call(c,"snprintf",(long)buf,64,(long)"%d-%s",42,(long)"x",junk);
  printf("snprintf (variadic through fixed cast) %ld '%s'\n",n,buf);
  return 0;}
