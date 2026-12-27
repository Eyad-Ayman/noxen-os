set -e; SP="${WORK:?folder with artdex/, bio2/ and the dex tools}"; ATL="${ATL:?folder of the Android layer build}"; J=$ATL/sysr/usr/lib/java; cd $ATL/oj
cp "$SP/Lam.java" .; javac -nowarn -XDignore.symbol.file Lam.java 2>&1 | grep -A3 error || true
for k in core-oj core-libart; do cp "$SP/artdex/$k-hostdex.jar" $k.old.jar; (cd "$SP"; python3 dexcls.py "$ATL/oj/$k.old.jar") > $k.list; mkdir -p out-$k; find out-$k -type f -delete
java Lam $J/core-all_classes.jar $k.list out-$k
(cd out-$k; java -Xmx3g -Xss16m -jar $J/dx.jar --dex --core-library --min-sdk-version=28 --output=../$k.dex .) 2>&1 | tail -15; ls -l $k.dex; done
