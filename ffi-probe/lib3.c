double nine(double a,double b,double c,double d,double e,double f,double g,double h,double i){return a+b+c+d+e+f+g+h+9*i;}
long seven(long a,long b,long c,long d,long e,long f,long g){return a+b+c+d+e+f+7*g;}
/* 8 longs and 10 doubles interleaved: longs 7,8 and doubles 9,10 go to the stack, in the order written */
double inter(long a,double p,long b,double q,long c,double r,long d,double s,long e,double t,long f,double u,
             long g,double v,long h,double w,double x,double y){
  return a+b+c+d+e+f+100*g+1000*h + p+q+r+s+t+u+v+w + 10000*x + 100000*y; }
int narrow(signed char a, unsigned short b, int c){ return a*10000 + b*10 + c; }
