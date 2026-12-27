import java.io.*; import java.nio.file.*; import java.util.*; import java.util.zip.*;
import jdk.internal.org.objectweb.asm.*; import jdk.internal.org.objectweb.asm.tree.*;
import static jdk.internal.org.objectweb.asm.Opcodes.*;
/** Lam IN.jar LIST OUTDIR: the classes named in LIST, their lambdas written out as small classes of their own */
public class Lam {
	static int made, sites, accessors;
	static Path out;
	static String wrap(Type t) {
		switch (t.getSort()) {
			case Type.BOOLEAN: return "java/lang/Boolean"; case Type.BYTE: return "java/lang/Byte"; case Type.CHAR: return "java/lang/Character";
			case Type.SHORT: return "java/lang/Short"; case Type.INT: return "java/lang/Integer"; case Type.LONG: return "java/lang/Long";
			case Type.FLOAT: return "java/lang/Float"; case Type.DOUBLE: return "java/lang/Double"; }
		return null;
	}
	static Type unwrap(Type t) {
		if (t.getSort() == Type.OBJECT)
			for (Type p : new Type[] {Type.BOOLEAN_TYPE, Type.BYTE_TYPE, Type.CHAR_TYPE, Type.SHORT_TYPE, Type.INT_TYPE, Type.LONG_TYPE, Type.FLOAT_TYPE, Type.DOUBLE_TYPE})
				if (wrap(p).equals(t.getInternalName())) return p;
		return null;
	}
	static boolean prim(Type t) { return t.getSort() < Type.ARRAY; }
	static void widen(MethodVisitor m, Type a, Type b) {
		if (a.equals(b)) return;
		int x = a.getSort(), y = b.getSort();
		boolean i = x == Type.BYTE || x == Type.CHAR || x == Type.SHORT || x == Type.INT;
		if (i && (y == Type.INT || y == Type.SHORT)) return;
		if (i && y == Type.LONG) m.visitInsn(I2L); else if (i && y == Type.FLOAT) m.visitInsn(I2F); else if (i && y == Type.DOUBLE) m.visitInsn(I2D);
		else if (x == Type.LONG && y == Type.FLOAT) m.visitInsn(L2F); else if (x == Type.LONG && y == Type.DOUBLE) m.visitInsn(L2D);
		else if (x == Type.FLOAT && y == Type.DOUBLE) m.visitInsn(F2D);
		else throw new IllegalStateException("widen " + a + " to " + b);
	}
	static void box(MethodVisitor m, Type a) { m.visitMethodInsn(INVOKESTATIC, wrap(a), "valueOf", "(" + a.getDescriptor() + ")L" + wrap(a) + ";", false); }
	static void convert(MethodVisitor m, Type a, Type b) {
		if (a.equals(b)) return;
		if (b.getSort() == Type.VOID) { if (a.getSort() != Type.VOID) m.visitInsn(a.getSize() == 2 ? POP2 : POP); return; }
		if (prim(a) && prim(b)) { widen(m, a, b); return; }
		if (prim(a)) { Type w = unwrap(b); if (w != null) { widen(m, a, w); box(m, w); } else box(m, a); return; }
		if (prim(b)) {
			Type w = unwrap(a);
			if (w == null) { w = b; m.visitTypeInsn(CHECKCAST, wrap(b)); }
			m.visitMethodInsn(INVOKEVIRTUAL, wrap(w), w.getClassName() + "Value", "()" + w.getDescriptor(), false);
			widen(m, w, b); return;
		}
		if (!b.getInternalName().equals("java/lang/Object")) m.visitTypeInsn(CHECKCAST, b.getInternalName());
	}
	static MethodNode find(ClassNode c, String name, String desc) { for (MethodNode m : (List<MethodNode>)c.methods) if (m.name.equals(name) && m.desc.equals(desc)) return m; return null; }
	static void write(String name, byte[] b) throws IOException { Path p = out.resolve(name + ".class"); Files.createDirectories(p.getParent()); Files.write(p, b); }

	/** the way to the method that does the work, open to the package */
	static Handle open(ClassNode c, Handle h, Map<String, Handle> known) {
		if (!h.getOwner().equals(c.name)) return h;
		MethodNode m = find(c, h.getName(), h.getDesc());
		String key = h.getTag() + h.getName() + h.getDesc();
		if (known.containsKey(key)) return known.get(key);
		if (m == null || (m.access & ACC_PRIVATE) == 0) return h;
		boolean face = (c.access & ACC_INTERFACE) != 0; int open = face ? ACC_PUBLIC : 0; Handle r;
		if (m.name.startsWith("lambda$") && (m.access & ACC_SYNTHETIC) != 0) {
			m.access = m.access & ~ACC_PRIVATE | open;
			if ((m.access & ACC_STATIC) == 0) { // the object becomes its first argument: the same places
				m.access |= ACC_STATIC; m.desc = "(L" + c.name + ";" + m.desc.substring(1);
				m.visibleParameterAnnotations = m.invisibleParameterAnnotations = null; m.signature = null; m.parameters = null;
			}
			r = new Handle(H_INVOKESTATIC, c.name, m.name, m.desc);
		} else {
			accessors++;
			Type[] a = Type.getArgumentTypes(h.getDesc()); boolean ctor = h.getTag() == H_NEWINVOKESPECIAL, stat = h.getTag() == H_INVOKESTATIC;
			List<Type> all = new ArrayList<>(); if (!ctor && !stat) all.add(Type.getObjectType(c.name)); all.addAll(Arrays.asList(a));
			Type ret = ctor ? Type.getObjectType(c.name) : Type.getReturnType(h.getDesc());
			MethodNode n = new MethodNode(ACC_STATIC | ACC_SYNTHETIC | open, "access$lambda$" + accessors, Type.getMethodDescriptor(ret, all.toArray(new Type[0])), null, null);
			if (ctor) { n.visitTypeInsn(NEW, c.name); n.visitInsn(DUP); }
			int at = 0; for (Type t : all) { n.visitVarInsn(t.getOpcode(ILOAD), at); at += t.getSize(); }
			n.visitMethodInsn(stat ? INVOKESTATIC : INVOKESPECIAL, c.name, h.getName(), h.getDesc(), false);
			n.visitInsn(ret.getOpcode(IRETURN)); n.maxLocals = at; n.maxStack = at + 3; c.methods.add(n);
			r = new Handle(H_INVOKESTATIC, c.name, n.name, n.desc);
		}
		known.put(key, r); return r;
	}

	static void lambda(ClassNode c, String own, InvokeDynamicInsnNode in, Handle h, Set<String> faces) throws IOException {
		boolean alt = in.bsm.getName().equals("altMetafactory");
		Type face = Type.getReturnType(in.desc); Type[] kept = Type.getArgumentTypes(in.desc);
		Type inst = (Type)in.bsmArgs[2]; List<Type> shapes = new ArrayList<>(); shapes.add((Type)in.bsmArgs[0]);
		Set<String> of = new LinkedHashSet<>(); of.add(face.getInternalName());
		if (alt) {
			int flags = (Integer)in.bsmArgs[3], at = 4;
			if ((flags & 1) != 0) of.add("java/io/Serializable");
			if ((flags & 2) != 0) for (int n = (Integer)in.bsmArgs[at++]; n > 0; n--) of.add(((Type)in.bsmArgs[at++]).getInternalName());
			if ((flags & 4) != 0) for (int n = (Integer)in.bsmArgs[at++]; n > 0; n--) shapes.add((Type)in.bsmArgs[at++]);
		}
		ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_MAXS);
		w.visit(V1_8, ACC_FINAL | ACC_SUPER | ACC_SYNTHETIC, own, null, "java/lang/Object", of.toArray(new String[0]));
		String fields = "("; for (int i = 0; i < kept.length; i++) { w.visitField(ACC_PRIVATE | ACC_FINAL | ACC_SYNTHETIC, "f" + i, kept[i].getDescriptor(), null, null); fields += kept[i].getDescriptor(); } fields += ")V";
		MethodVisitor m = w.visitMethod(ACC_PRIVATE | ACC_SYNTHETIC, "<init>", fields, null, null); m.visitCode();
		m.visitVarInsn(ALOAD, 0); m.visitMethodInsn(INVOKESPECIAL, "java/lang/Object", "<init>", "()V", false);
		int at = 1; for (int i = 0; i < kept.length; i++) { m.visitVarInsn(ALOAD, 0); m.visitVarInsn(kept[i].getOpcode(ILOAD), at); at += kept[i].getSize(); m.visitFieldInsn(PUTFIELD, own, "f" + i, kept[i].getDescriptor()); }
		m.visitInsn(RETURN); m.visitMaxs(0, 0); m.visitEnd();
		if (kept.length == 0) {
			w.visitField(ACC_STATIC | ACC_FINAL | ACC_SYNTHETIC, "one", "L" + own + ";", null, null);
			m = w.visitMethod(ACC_STATIC, "<clinit>", "()V", null, null); m.visitCode(); m.visitTypeInsn(NEW, own); m.visitInsn(DUP); m.visitMethodInsn(INVOKESPECIAL, own, "<init>", "()V", false); m.visitFieldInsn(PUTSTATIC, own, "one", "L" + own + ";"); m.visitInsn(RETURN); m.visitMaxs(0, 0); m.visitEnd();
		}
		m = w.visitMethod(ACC_STATIC | ACC_SYNTHETIC, "make", in.desc, null, null); m.visitCode();
		if (kept.length == 0) m.visitFieldInsn(GETSTATIC, own, "one", "L" + own + ";");
		else { m.visitTypeInsn(NEW, own); m.visitInsn(DUP); at = 0; for (Type t : kept) { m.visitVarInsn(t.getOpcode(ILOAD), at); at += t.getSize(); } m.visitMethodInsn(INVOKESPECIAL, own, "<init>", fields, false); }
		m.visitInsn(ARETURN); m.visitMaxs(0, 0); m.visitEnd();
		boolean ctor = h.getTag() == H_NEWINVOKESPECIAL, stat = h.getTag() == H_INVOKESTATIC;
		List<Type> want = new ArrayList<>(); if (!ctor && !stat) want.add(Type.getObjectType(h.getOwner())); want.addAll(Arrays.asList(Type.getArgumentTypes(h.getDesc())));
		Type gives = ctor ? Type.getObjectType(h.getOwner()) : Type.getReturnType(h.getDesc());
		Set<String> done = new HashSet<>(); Type[] real = inst.getArgumentTypes();
		for (Type s : shapes) {
			if (!done.add(s.getDescriptor())) continue;
			m = w.visitMethod(ACC_PUBLIC, in.name, s.getDescriptor(), null, null); m.visitCode();
			if (ctor) { m.visitTypeInsn(NEW, h.getOwner()); m.visitInsn(DUP); }
			int k = 0; for (int i = 0; i < kept.length; i++, k++) { m.visitVarInsn(ALOAD, 0); m.visitFieldInsn(GETFIELD, own, "f" + i, kept[i].getDescriptor()); if (!kept[i].equals(want.get(k)) && prim(kept[i])) throw new IllegalStateException("kept " + own); else if (!kept[i].equals(want.get(k)) && !want.get(k).getInternalName().equals("java/lang/Object")) m.visitTypeInsn(CHECKCAST, want.get(k).getInternalName()); }
			Type[] got = s.getArgumentTypes(); at = 1;
			for (int i = 0; i < got.length; i++, k++) { m.visitVarInsn(got[i].getOpcode(ILOAD), at); at += got[i].getSize(); if (!prim(got[i]) && !prim(real[i])) { convert(m, got[i], real[i]); } else if (!got[i].equals(real[i])) throw new IllegalStateException("shape " + own + s + inst); convert(m, real[i], want.get(k)); }
			if (k != want.size()) throw new IllegalStateException("count " + own + " " + h + " " + in.desc + inst);
			int op = ctor ? INVOKESPECIAL : stat ? INVOKESTATIC : h.getTag() == H_INVOKEINTERFACE ? INVOKEINTERFACE : INVOKEVIRTUAL;
			if (h.getTag() == H_INVOKESPECIAL) throw new IllegalStateException("special " + own + h);
			m.visitMethodInsn(op, h.getOwner(), h.getName(), h.getDesc(), op == INVOKEINTERFACE || op == INVOKESTATIC && faces.contains(h.getOwner()));
			Type back = s.getReturnType(), mid = inst.getReturnType();
			if (back.getSort() == Type.VOID) convert(m, gives, back); else { convert(m, gives, mid); if (!mid.equals(back) && (prim(mid) || prim(back))) throw new IllegalStateException("back " + own); }
			m.visitInsn(back.getOpcode(IRETURN)); m.visitMaxs(0, 0); m.visitEnd();
		}
		w.visitEnd(); write(own, w.toByteArray()); made++;
	}

	public static void main(String[] a) throws Exception {
		out = Paths.get(a[2]); ZipFile z = new ZipFile(a[0]); List<String> list = Files.readAllLines(Paths.get(a[1])); Set<String> faces = new HashSet<>(), names = new HashSet<>(list);
		Map<String, byte[]> all = new LinkedHashMap<>(); List<String> lost = new ArrayList<>();
		for (String n : list) {
			ZipEntry e = z.getEntry(n + ".class"); if (e == null) { lost.add(n); continue; }
			ByteArrayOutputStream o = new ByteArrayOutputStream(); byte[] b = new byte[65536]; try (InputStream i = z.getInputStream(e)) { for (int k; (k = i.read(b)) > 0; ) o.write(b, 0, k); }
			all.put(n, o.toByteArray()); if ((new ClassReader(o.toByteArray()).getAccess() & ACC_INTERFACE) != 0) faces.add(n);
		}
		for (Map.Entry<String, byte[]> e : all.entrySet()) {
			ClassNode c = new ClassNode(); new ClassReader(e.getValue()).accept(c, 0); int n = 0; Map<String, Handle> known = new HashMap<>();
			for (MethodNode m : new ArrayList<>((List<MethodNode>)c.methods)) {
				for (AbstractInsnNode i = m.instructions.getFirst(), next; i != null; i = next) {
					next = i.getNext(); if (!(i instanceof InvokeDynamicInsnNode)) continue;
					InvokeDynamicInsnNode in = (InvokeDynamicInsnNode)i; sites++;
					if (!in.bsm.getOwner().equals("java/lang/invoke/LambdaMetafactory")) throw new IllegalStateException(c.name + " " + in.bsm);
					String own = c.name + "$$Lambda$" + n++; if (names.contains(own)) throw new IllegalStateException(own);
					lambda(c, own, in, open(c, (Handle)in.bsmArgs[1], known), faces);
					m.instructions.set(i, new MethodInsnNode(INVOKESTATIC, own, "make", in.desc, false));
				}
			}
			if (n == 0) { write(e.getKey(), e.getValue()); continue; }
			ClassWriter w = new ClassWriter(0); c.accept(w); write(e.getKey(), w.toByteArray());
		}
		System.out.println("classes " + all.size() + ", lambdas " + sites + ", new classes " + made + ", helpers " + accessors + ", not found " + lost.size() + " " + lost);
	}
}
