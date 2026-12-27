# makes GLES30.java and its C half from one list; letters: i int, f float, b boolean, l long, S String,
# I/F/L an array (with its place) or a buffer, P a buffer or a place in the bound buffer, O a buffer only
SPEC="""v glReadBuffer i
v glDrawRangeElements iiiiiP
v glTexImage3D iiiiiiiiiP
v glTexSubImage3D iiiiiiiiiiP
v glCopyTexSubImage3D iiiiiiiii
v glCompressedTexImage3D iiiiiiiiP
v glCompressedTexSubImage3D iiiiiiiiiiP
v glGenQueries iI
v glDeleteQueries iI
b glIsQuery i
v glBeginQuery ii
v glEndQuery i
v glGetQueryiv iiI
v glGetQueryObjectuiv iiI
b glUnmapBuffer i
v glDrawBuffers iI
v glUniformMatrix2x3fv iibF
v glUniformMatrix3x2fv iibF
v glUniformMatrix2x4fv iibF
v glUniformMatrix4x2fv iibF
v glUniformMatrix3x4fv iibF
v glUniformMatrix4x3fv iibF
v glBlitFramebuffer iiiiiiiiii
v glRenderbufferStorageMultisample iiiii
v glFramebufferTextureLayer iiiii
v glFlushMappedBufferRange iii
v glBindVertexArray i
v glDeleteVertexArrays iI
v glGenVertexArrays iI
b glIsVertexArray i
v glGetIntegeri_v iiI
v glBeginTransformFeedback i
v glEndTransformFeedback -
v glBindBufferRange iiiii
v glBindBufferBase iii
v glVertexAttribIPointer iiiiP
v glGetVertexAttribIiv iiI
v glGetVertexAttribIuiv iiI
v glVertexAttribI4i iiiii
v glVertexAttribI4ui iiiii
v glVertexAttribI4iv iI
v glVertexAttribI4uiv iI
v glGetUniformuiv iiI
i glGetFragDataLocation iS
v glUniform1ui ii
v glUniform2ui iii
v glUniform3ui iiii
v glUniform4ui iiiii
v glUniform1uiv iiI
v glUniform2uiv iiI
v glUniform3uiv iiI
v glUniform4uiv iiI
v glClearBufferiv iiI
v glClearBufferuiv iiI
v glClearBufferfv iiF
v glClearBufferfi iifi
S glGetStringi ii
v glCopyBufferSubData iiiii
v glGetActiveUniformsiv iiIiI
i glGetUniformBlockIndex iS
v glGetActiveUniformBlockiv iiiI
v glUniformBlockBinding iii
v glDrawArraysInstanced iiii
v glDrawElementsInstanced iiiPi
l glFenceSync ii
b glIsSync l
v glDeleteSync l
i glClientWaitSync lil
v glWaitSync lil
v glGetInteger64v iL
v glGetSynciv liiII
v glGetInteger64i_v iiL
v glGetBufferParameteri64v iiL
v glGenSamplers iI
v glDeleteSamplers iI
b glIsSampler i
v glBindSampler ii
v glSamplerParameteri iii
v glSamplerParameteriv iiI
v glSamplerParameterf iif
v glSamplerParameterfv iiF
v glGetSamplerParameteriv iiI
v glGetSamplerParameterfv iiF
v glVertexAttribDivisor ii
v glBindTransformFeedback ii
v glDeleteTransformFeedbacks iI
v glGenTransformFeedbacks iI
b glIsTransformFeedback i
v glPauseTransformFeedback -
v glResumeTransformFeedback -
v glGetProgramBinary iiIIO
v glProgramBinary iiOi
v glProgramParameteri iii
v glInvalidateFramebuffer iiI
v glInvalidateSubFramebuffer iiIiiii
v glTexStorage2D iiiii
v glTexStorage3D iiiiii
v glGetInternalformativ iiiiI"""
JT={"i":"int","f":"float","b":"boolean","l":"long","S":"String","v":"void"}
CT={"i":"jint","f":"jfloat","b":"jboolean","l":"jlong","S":"jstring","v":"void"}
SG={"i":"I","f":"F","b":"Z","l":"J","S":"Ljava_lang_String_2"}
AR={"I":("int","jint","Int","_3I"),"F":("float","jfloat","Float","_3F"),"L":("long","jlong","Long","_3J")}
java=[]; c=[]
def make(ret,name,args,buf):
    jp=[];cp=[];sig="";pre=[];call=[];post=[]
    for k,a in enumerate(args):
        n="a%d"%k
        if a in "ifblS":
            jp.append(JT[a]+" "+n); cp.append(CT[a]+" "+n); sig+=SG[a]
            if a=="S":
                pre.append("const char *%s_s = %s ? (*env)->GetStringUTFChars(env, %s, NULL) : NULL;"%(n,n,n)); call.append(n+"_s")
                post.append("if (%s_s)\n\t\t(*env)->ReleaseStringUTFChars(env, %s, %s_s);"%(n,n,n))
            elif a=="l": call.append("(void *)(intptr_t)"+n if "Sync" in name and k==0 or name=="glGetSynciv" else "(GLuint64)"+n)
            else: call.append(n)
        elif a in "PO" or buf:
            if a=="P" and not buf:
                jp.append("int "+n); cp.append("jint "+n); sig+="I"; call.append("(void *)(intptr_t)"+n); continue
            t="java.nio."+({"I":"Int","F":"Float","L":"Long"}.get(a,"")+"Buffer")
            jp.append(t+" "+n); cp.append("jobject "+n); sig+="L"+t.replace(".","_")+"_2"
            pre.append("jarray %s_a = NULL;\n\tjbyte *%s_b = NULL;\n\tvoid *%s_p = get_nio_buffer(env, %s, &%s_a, &%s_b);"%((n,)*6)); call.append(n+"_p")
            post.append("release_nio_buffer(env, %s_a, %s_b);"%(n,n))
        else:
            jt,ct,big,sg=AR[a]
            jp.append(jt+"[] "+n+", int "+n+"_at"); cp.append("j%sArray %s, jint %s_at"%(jt,n,n)); sig+=sg+"I"
            pre.append("%s *%s_p = %s ? (*env)->Get%sArrayElements(env, %s, NULL) : NULL;"%(ct,n,n,big,n)); call.append("%s_p ? (void *)(%s_p + %s_at) : NULL"%(n,n,n))
            post.append("if (%s_p)\n\t\t(*env)->Release%sArrayElements(env, %s, %s_p, 0);"%(n,big,n,n))
    java.append("\tpublic static native %s %s(%s);"%(JT[ret],name,", ".join(jp)))
    run="%s(%s)"%(name,", ".join(call))
    if ret=="v": body=pre+[run+";"]+post
    elif ret=="S": body=pre+["return _JSTRING((const char *)%s);"%run]
    elif ret=="l": body=pre+["return (jlong)(intptr_t)%s;"%run]
    else: body=pre+["%s out = %s;"%(CT[ret],run)]+post+["return out;"]
    c.append("JNIEXPORT %s JNICALL Java_android_opengl_GLES30_%s__%s(%s)\n{\n\t%s\n}\n"%(CT[ret],name.replace("_","_1"),sig,", ".join(["JNIEnv *env","jclass this"]+cp),"\n\t".join(body)))
for l in SPEC.split("\n"):
    ret,name,args=l.split(); args="" if args=="-" else args
    many=any(x in "IFLP" for x in args)
    make(ret,name,args,False)
    if many: make(ret,name,args,True)
java.append("""	public static native java.nio.Buffer glMapBufferRange(int target, int offset, int length, int access);
	public static native java.nio.Buffer glGetBufferPointerv(int target, int pname);
	public static native void glTransformFeedbackVaryings(int program, String[] varyings, int mode);
	public static native void glGetUniformIndices(int program, String[] names, int[] out, int at);
	public static void glGetUniformIndices(int program, String[] names, java.nio.IntBuffer out) {
		int[] all = new int[names.length];
		glGetUniformIndices(program, names, all, 0);
		for (int i = 0; i < all.length; i++)
			out.put(out.position() + i, all[i]);
	}
	public static native String glGetActiveUniformBlockName(int program, int index);
	public static native String glGetTransformFeedbackVarying(int program, int index, int[] size, int size_at, int[] type, int type_at);""")
c.append("""static jobject mapped(JNIEnv *env, void *at, jlong size)
{
	if (!at)
		return NULL;
	jobject b = (*env)->NewDirectByteBuffer(env, at, size);
	jclass order = (*env)->FindClass(env, "java/nio/ByteOrder");
	jobject native = (*env)->CallStaticObjectMethod(env, order, (*env)->GetStaticMethodID(env, order, "nativeOrder", "()Ljava/nio/ByteOrder;"));
	return (*env)->CallObjectMethod(env, b, (*env)->GetMethodID(env, (*env)->FindClass(env, "java/nio/ByteBuffer"), "order", "(Ljava/nio/ByteOrder;)Ljava/nio/ByteBuffer;"), native);
}

JNIEXPORT jobject JNICALL Java_android_opengl_GLES30_glMapBufferRange(JNIEnv *env, jclass this, jint target, jint offset, jint length, jint access)
{
	return mapped(env, glMapBufferRange(target, offset, length, access), length);
}

JNIEXPORT jobject JNICALL Java_android_opengl_GLES30_glGetBufferPointerv(JNIEnv *env, jclass this, jint target, jint pname)
{
	void *at = NULL;
	GLint64 length = 0;
	glGetBufferPointerv(target, pname, &at);
	glGetBufferParameteri64v(target, GL_BUFFER_MAP_LENGTH, &length);
	return mapped(env, at, length);
}

static char **words(JNIEnv *env, jobjectArray from, int *count)
{
	const int n = *count = (*env)->GetArrayLength(env, from);
	char **all = g_new0(char *, n + 1);
	for (int i = 0; i < n; i++) {
		jstring one = (*env)->GetObjectArrayElement(env, from, i);
		const char *s = (*env)->GetStringUTFChars(env, one, NULL);
		all[i] = g_strdup(s);
		(*env)->ReleaseStringUTFChars(env, one, s);
		(*env)->DeleteLocalRef(env, one);
	}
	return all;
}

JNIEXPORT void JNICALL Java_android_opengl_GLES30_glTransformFeedbackVaryings(JNIEnv *env, jclass this, jint program, jobjectArray names, jint mode)
{
	int n;
	char **all = words(env, names, &n);
	glTransformFeedbackVaryings(program, n, (const char *const *)all, mode);
	g_strfreev(all);
}

JNIEXPORT void JNICALL Java_android_opengl_GLES30_glGetUniformIndices__I_3Ljava_lang_String_2_3II(JNIEnv *env, jclass this, jint program, jobjectArray names, jintArray out, jint at)
{
	int n;
	char **all = words(env, names, &n);
	GLuint *found = g_new0(GLuint, n + 1);
	glGetUniformIndices(program, n, (const char *const *)all, found);
	(*env)->SetIntArrayRegion(env, out, at, n, (jint *)found);
	g_free(found);
	g_strfreev(all);
}

JNIEXPORT jstring JNICALL Java_android_opengl_GLES30_glGetActiveUniformBlockName(JNIEnv *env, jclass this, jint program, jint index)
{
	char name[512] = "";
	glGetActiveUniformBlockName(program, index, sizeof(name), NULL, name);
	return _JSTRING(name);
}

JNIEXPORT jstring JNICALL Java_android_opengl_GLES30_glGetTransformFeedbackVarying(JNIEnv *env, jclass this, jint program, jint index, jintArray size, jint size_at, jintArray type, jint type_at)
{
	char name[512] = "";
	GLsizei count = 0;
	GLenum kind = 0;
	glGetTransformFeedbackVarying(program, index, sizeof(name), NULL, &count, &kind, name);
	(*env)->SetIntArrayRegion(env, size, size_at, 1, &count);
	(*env)->SetIntArrayRegion(env, type, type_at, 1, (jint *)&kind);
	return _JSTRING(name);
}
""")
JAVA="package android.opengl;\n\n/** OpenGL ES 3.0: tools/android/gl30.py writes this and its C half */\npublic class GLES30 extends GLES20 {\n"+"\n".join(java)+"\n}\n"
C="/* written by tools/android/gl30.py */\n#include <GLES3/gl3.h>\n#include <glib.h>\n#include <EGL/egl.h>\n\n/* libGL.so has no name for this one */\nstatic void internalformativ(GLenum target, GLenum format, GLenum what, GLsizei size, GLint *to)\n{\n	static void (*f)(GLenum, GLenum, GLenum, GLsizei, GLint *);\n	if (!f)\n		f = (void *)eglGetProcAddress(\"glGetInternalformativ\");\n	if (f)\n		f(target, format, what, size, to);\n}\n#define glGetInternalformativ internalformativ\n\n"+"\n".join(c)
