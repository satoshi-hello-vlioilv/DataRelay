/* 段 9g: 試験を「別の日」に流して確かめる道具（Linux 専用）。時計と、ファイルの更新時刻の見え方を、決めた秒数だけずらす。
 * 使い方（リポジトリの直下から）:
 *   gcc -shared -fPIC -O2 -o /tmp/fakedate.so tests/tools/fakedate.c -ldl
 *   sh tests/tools/fakedate.sh 2028-02-29 python -m unittest tests.test_rust_parity
 * time・gettimeofday・clock_gettime（REALTIME）を FK_OFFSET 秒ずらし、stat 系が返す更新・参照・変更時刻も同じだけずらし、
 * utime 系が書く時刻は逆にずらす（ずらした世界の「いま」に書いたファイルが、ずらした世界で今に見える。時計だけずらすと、
 * 保管日数などファイルの時刻と「いま」を比べる試験が、実際に別の日に流したときと違う答えになる）。
 * 試験が答えに今日を入れていないかを、日付を変えて流して確かめるためだけの物で、試験の本体には入らない。 */
#define _GNU_SOURCE
#include <time.h>
#include <sys/time.h>
#include <stdlib.h>
#include <dlfcn.h>
static long off(void){static int init=0;static long o=0;if(!init){const char*s=getenv("FK_OFFSET");if(s)o=atol(s);init=1;}return o;}
int clock_gettime(clockid_t c,struct timespec*t){static int(*f)(clockid_t,struct timespec*);if(!f)f=dlsym(RTLD_NEXT,"clock_gettime");int r=f(c,t);if(r==0&&(c==CLOCK_REALTIME||c==CLOCK_REALTIME_COARSE))t->tv_sec+=off();return r;}
int gettimeofday(struct timeval*tv,void*tz){static int(*f)(struct timeval*,void*);if(!f)f=dlsym(RTLD_NEXT,"gettimeofday");int r=f(tv,tz);if(r==0&&tv)tv->tv_sec+=off();return r;}
time_t time(time_t*p){struct timespec t;clock_gettime(CLOCK_REALTIME,&t);if(p)*p=t.tv_sec;return t.tv_sec;}
#include <sys/stat.h>
#include <sys/types.h>
#include <fcntl.h>
#include <errno.h>
static void shs(struct stat*s){s->st_mtim.tv_sec+=off();s->st_atim.tv_sec+=off();s->st_ctim.tv_sec+=off();}
int stat(const char*p,struct stat*s){static int(*f)(const char*,struct stat*);if(!f)f=dlsym(RTLD_NEXT,"stat");int r=f(p,s);if(r==0)shs(s);return r;}
int lstat(const char*p,struct stat*s){static int(*f)(const char*,struct stat*);if(!f)f=dlsym(RTLD_NEXT,"lstat");int r=f(p,s);if(r==0)shs(s);return r;}
int fstat(int fd,struct stat*s){static int(*f)(int,struct stat*);if(!f)f=dlsym(RTLD_NEXT,"fstat");int r=f(fd,s);if(r==0)shs(s);return r;}
int fstatat(int d,const char*p,struct stat*s,int fl){static int(*f)(int,const char*,struct stat*,int);if(!f)f=dlsym(RTLD_NEXT,"fstatat");int r=f(d,p,s,fl);if(r==0)shs(s);return r;}
int statx(int d,const char*p,int fl,unsigned m,struct statx*s){static int(*f)(int,const char*,int,unsigned,struct statx*);if(!f)f=dlsym(RTLD_NEXT,"statx");int r=f(d,p,fl,m,s);if(r==0){s->stx_mtime.tv_sec+=off();s->stx_atime.tv_sec+=off();s->stx_ctime.tv_sec+=off();s->stx_btime.tv_sec+=off();}return r;}
int stat64(const char*p,struct stat64*s){return stat(p,(struct stat*)s);}
int lstat64(const char*p,struct stat64*s){return lstat(p,(struct stat*)s);}
int fstat64(int fd,struct stat64*s){return fstat(fd,(struct stat*)s);}
int fstatat64(int d,const char*p,struct stat64*s,int fl){return fstatat(d,p,(struct stat*)s,fl);}
#include <utime.h>
#ifndef UTIME_NOW
#define UTIME_NOW ((1l<<30)-1l)
#define UTIME_OMIT ((1l<<30)-2l)
#endif
static void ut2(const struct timespec*in,struct timespec*out){for(int i=0;i<2;i++){out[i]=in[i];if(in[i].tv_nsec!=UTIME_NOW&&in[i].tv_nsec!=UTIME_OMIT)out[i].tv_sec-=off();}}
int utimensat(int d,const char*p,const struct timespec t[2],int fl){static int(*f)(int,const char*,const struct timespec*,int);if(!f)f=dlsym(RTLD_NEXT,"utimensat");if(!t)return f(d,p,t,fl);struct timespec o[2];ut2(t,o);return f(d,p,o,fl);}
int futimens(int fd,const struct timespec t[2]){static int(*f)(int,const struct timespec*);if(!f)f=dlsym(RTLD_NEXT,"futimens");if(!t)return f(fd,t);struct timespec o[2];ut2(t,o);return f(fd,o);}
int utimes(const char*p,const struct timeval t[2]){static int(*f)(const char*,const struct timeval*);if(!f)f=dlsym(RTLD_NEXT,"utimes");if(!t)return f(p,t);struct timeval o[2]={t[0],t[1]};o[0].tv_sec-=off();o[1].tv_sec-=off();return f(p,o);}
int utime(const char*p,const struct utimbuf*t){static int(*f)(const char*,const struct utimbuf*);if(!f)f=dlsym(RTLD_NEXT,"utime");if(!t)return f(p,t);struct utimbuf o={t->actime-off(),t->modtime-off()};return f(p,&o);}
