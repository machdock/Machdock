#!/bin/bash
# Builds Machdock's own Swift libraries for macOS on Windows; ARCH=arm64 builds them for Apple's chips (default x86_64).
# SWIFT_WIN=<unpacked Windows toolchain usr> SWIFT_MAC=<unpacked macOS toolchain>/usr/lib/swift OUT=<folder> bash swiftui/build.sh
# Both toolchains: swift.org 5.10.1. OUT must already hold the libraries named in THIRD_PARTY_NOTICES.md
# and libc++.1.dylib (runtime/cxx/build.sh). Afterwards: python swiftui/pack.py OUT assets/swift
A=${ARCH:-x86_64}; W="$(cd "$(dirname "$0")" && pwd)"; export PATH="$SWIFT_WIN/bin:$PATH"
O=$OUT.work; mkdir -p "$O/mod" "$O/mod2" "$O/fnsrc"; m(){ cygpath -m "$1"; }
F="-target $A-apple-macosx11.0 -sdk $(m $W/sdk) -resource-dir $(m $SWIFT_MAC) -I $(m $O/mod) -module-cache-path $(m $O/cache) -swift-version 5 -enable-objc-interop -disable-availability-checking -disable-implicit-concurrency-module-import -disable-implicit-string-processing-module-import"
T="$(m $W/stubs/libswiftCoreGraphics.tbd) $(m $W/stubs/libswiftObjectiveC.tbd)"
fe(){ swift-frontend.exe "$@" $F || exit 1; }
src(){ for f in "$1"/*.swift; do m "$f"; done; }
# lib <module> <file name> <install name> <source folder> [options]
lib(){ n=$1; file=$2; at=$3; from=$4; shift 4
 fe -c -O -disable-all-autolinking -wmo -module-name $n "$@" -enable-library-evolution -parse-as-library -emit-module -emit-module-path $(m $O/mod/$n.swiftmodule) -o $(m $O/$n.o) $(src $from)
 MSYS2_ARG_CONV_EXCL="/usr;/System" ld64.lld.exe -dylib -arch $A -platform_version macos 11.0 11.0 -undefined dynamic_lookup -install_name $at -o $(m $OUT/$file) $(m $O/$n.o) $(m $OUT/libswiftCore.dylib) ${LINK-$(m $OUT/libswift_Concurrency.dylib) $X $T} || exit 1; }
sw(){ n=$1; shift; lib $n libswift$n.dylib /usr/lib/swift/libswift$n.dylib "$W/$n" "$@"; }
for n in ObjectiveC CoreGraphics; do fe -emit-module -module-name $n -import-underlying-module -emit-module-path $(m $O/mod/$n.swiftmodule) -parse-as-library $(m $W/stubs/$n.swift); done
fe -emit-module -module-name Foundation -import-underlying-module -enable-library-evolution -emit-module-path $(m $O/mod/Foundation.swiftmodule) -parse-as-library $(m $W/stubs/Foundation.swift)
fe -emit-module -module-name Darwin -enable-library-evolution -emit-module-path $(m $O/mod2/Darwin.swiftmodule) -parse-as-library $(m $W/stubs/Darwin.swift)
# `//@EACH A B … //@END` repeats a block for each name; `@F` marks what Apple keeps in Foundation itself.
python -I - "$(m $W/FoundationNew)" "$(m $O/fnsrc)" <<'P'
import sys,os,re
src,dst=sys.argv[1:]
for f in os.listdir(src):
    t=open(src+'/'+f,encoding='utf-8').read()
    def each(m): return ''.join(m[2].replace('@T',n).rstrip().replace('\n','; ')+'; ' for n in m[1].split())+'\n'*(m[0].count('\n'))
    t=re.sub(r'//@EACH (.*)\n((?:.*\n)*?)//@END\n',each,t)
    t=re.sub(r'(?<![\w@])@F(?= )','@available(macOS 11, *) @_originallyDefinedIn(module: "Foundation", macOS 11.1)',t)
    open(dst+'/'+f,'w',encoding='utf-8',newline='\n').write(t)
P
lib FoundationNew libswiftFoundationNew.dylib /usr/lib/swift/libswiftFoundationNew.dylib "$O/fnsrc"
for n in SwiftNew os DeveloperToolsSupport Symbols IOKit; do sw $n; done
for n in UniformTypeIdentifiers AppKit; do sw $n -import-underlying-module; done
at=/System/Library/Frameworks
# Combine names only the core library: the Dispatch and Foundation libraries need it loaded before them.
LINK= lib Combine Combine $at/Combine.framework/Versions/A/Combine "$W/Combine"; X=$(m $OUT/Combine)
sw CoreTransferable
lib SwiftUI SwiftUI $at/SwiftUI.framework/Versions/A/SwiftUI "$W/SwiftUI"
sw SwiftData; sw Accessibility; sw Synchronization; sw Network -I $(m $O/mod2)
for n in AppIntents StoreKit _StoreKit_SwiftUI VisionKit; do sw $n; done
