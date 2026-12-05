/* Minimal SDL2 stand-in for the webOS smoke test (tools/webos-smoke-test.sh).
 * Pretends a window and GL context exist, then sends SDL_QUIT once after
 * SMOKE_FRAMES frames so the real app runs its startup and main loop under qemu. */
#define SMOKE_FRAMES 120
#include <stdint.h>
#include <string.h>
#include <stdio.h>
#include <stdlib.h>
static int quit_sent = 0;
int SDL_Init(uint32_t f){ fprintf(stderr,"[smoke] SDL_Init\n"); return 0; }
void SDL_Quit(void){ fprintf(stderr,"[smoke] SDL_Quit\n"); }
int SDL_SetHint(const char*n,const char*v){ return 1; }
int SDL_GL_SetAttribute(int a,int v){ return 0; }
void* SDL_CreateWindow(const char*t,int x,int y,int w,int h,uint32_t f){ fprintf(stderr,"[smoke] CreateWindow %dx%d\n",w,h); return (void*)0x1000; }
void SDL_DestroyWindow(void*w){}
void* SDL_GL_CreateContext(void*w){ fprintf(stderr,"[smoke] GL context\n"); return (void*)0x2000; }
void SDL_GL_DeleteContext(void*c){}
int SDL_GL_SetSwapInterval(int i){ return 0; }
static int swaps=0;
void SDL_GL_SwapWindow(void*w){ swaps++; if(swaps%50==0) fprintf(stderr,"[smoke] frame %d\n",swaps); }
void SDL_GL_GetDrawableSize(void*w,int*x,int*y){ if(x)*x=1920; if(y)*y=1080; }
int SDL_PollEvent(void*ev){ if(swaps>=SMOKE_FRAMES && !quit_sent){ quit_sent=1; memset(ev,0,56); *(uint32_t*)ev=0x100; return 1;} return 0; }
char* SDL_GetBasePath(void){ const char*b=getenv("FAKE_BASE"); return b?strdup(b):NULL; }
void SDL_free(void*p){ free(p); }
static uint32_t ticks=0; uint32_t SDL_GetTicks(void){ return ticks+=16; }
void SDL_Delay(uint32_t ms){}
const char* SDL_GetError(void){ return "fake"; }
