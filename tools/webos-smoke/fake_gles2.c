/* No-op GLES2 stand-in for the webOS smoke test; shaders always compile and link. */
#include <stdint.h>
#define V(n) void n(){}
V(glViewport) V(glClearColor) V(glClear) V(glEnable) V(glDisable) V(glBlendFunc) V(glScissor)
V(glShaderSource) V(glCompileShader) V(glAttachShader) V(glBindAttribLocation) V(glLinkProgram)
V(glUseProgram) V(glDeleteShader) V(glDeleteProgram) V(glUniform1i) V(glUniform2f)
V(glDeleteTextures) V(glBindTexture) V(glTexParameteri) V(glTexImage2D) V(glTexSubImage2D)
V(glPixelStorei) V(glActiveTexture) V(glEnableVertexAttribArray) V(glVertexAttribPointer)
V(glDrawArrays) V(glBindFramebuffer)
static unsigned next=1;
unsigned glCreateShader(unsigned t){ return next++; }
unsigned glCreateProgram(void){ return next++; }
void glGetShaderiv(unsigned s,unsigned p,int*o){ if(o)*o=1; }
void glGetProgramiv(unsigned s,unsigned p,int*o){ if(o)*o=1; }
void glGetShaderInfoLog(unsigned s,int m,int*l,char*b){ if(l)*l=0; if(b&&m)b[0]=0; }
void glGetProgramInfoLog(unsigned s,int m,int*l,char*b){ if(l)*l=0; if(b&&m)b[0]=0; }
int glGetUniformLocation(unsigned p,const char*n){ return 0; }
void glGenTextures(int n,unsigned*t){ for(int i=0;i<n;i++) t[i]=next++; }
