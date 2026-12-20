# Builds libc++/libc++abi/libunwind for macOS from the LLVM sources that come with Zig; ARCH=aarch64 for Apple's chips (default x86_64).
# bash build.sh <zig folder> <output dylib> <work folder>
set -e
A=${ARCH:-x86_64}
SRC=$(cygpath -m "$(cd "$(dirname "$0")" && pwd)")
Z=$(cygpath -m "$1"); L=$Z/lib; OUT=$2; mkdir -p "$3"; cd "$3"; mkdir -p o; rm -f o/fail
export ZIG_LOCAL_CACHE_DIR=$PWD/zc ZIG_GLOBAL_CACHE_DIR=$PWD/zg
C="-target $A-macos.13.0 -O2 -fno-sanitize=all -fvisibility=default -w -DNDEBUG -D_LIBCPP_DISABLE_VISIBILITY_ANNOTATIONS_OFF -I$L/libcxxabi/include -I$L/libcxx/src -I$L/libcxxabi/src -I$L/libunwind/include -I$L/libcxx/libc"
X="-std=c++23 -fexceptions -frtti -D_LIBCPP_BUILDING_LIBRARY -D_LIBCXXABI_BUILDING_LIBRARY -DLIBCXX_BUILDING_LIBCXXABI -DLIBCXXABI_USE_LLVM_UNWINDER=1 -D_LIBCPP_ENABLE_CXX17_REMOVED_AUTO_PTR"
one() { f=$1; o=o/$(echo "${f#$L/}" | tr '/' '_').o; [ "$o" -nt "$f" ] && return 0
  case $f in *.cpp) "$Z/zig.exe" c++ $C $X -c "$f" -o "$o";; *) "$Z/zig.exe" cc $C -fexceptions -c "$f" -o "$o";; esac || { rm -f "$o"; echo "$f" >> o/fail; }; }
export -f one; export L Z C X
F=$(ls $L/libcxx/src/*.cpp $L/libcxx/src/filesystem/*.cpp $L/libcxx/src/ryu/*.cpp $L/libcxxabi/src/*.cpp $L/libunwind/src/*.cpp $L/libunwind/src/*.c $L/libunwind/src/*.S | grep -v "noexception\|aix\|seh\|Wasm\|EHABI\|gcc_personality\|libdispatch")
echo "$F" | xargs -P 6 -I{} bash -c 'one {}' 2>o/log || true
cat o/fail 2>/dev/null && exit 1
"$Z/zig.exe" c++ $C $X -c "$SRC/objcexc.cpp" -o o/objcexc.o
"$Z/zig.exe" cc -target $A-macos.13.0 -O2 -fno-builtin -fno-sanitize=all -w -c "$SRC/cext.c" -o o/cext.o
MSYS2_ARG_CONV_EXCL="/usr/lib" "$Z/zig.exe" cc -undefined dynamic_lookup -target $A-macos.13.0 -shared -nostdlib++ -Wl,-s -install_name /usr/lib/libc++.1.dylib -o "$OUT" o/*.o -lc
