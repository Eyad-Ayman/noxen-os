set -e; SP="${WORK:?folder with artdex/, bio2/ and the dex tools}"; ATL="${ATL:?folder of the Android layer build}"; O=$ATL/oj; cd "$SP"; python3 ojz.py
for k in core-oj core-libart; do
python3 dexcls.py $O/$k.old.jar m | sort > $O/$k.m0; python3 dexcls.py bio2/$k-hostdex.jar m | sort > $O/$k.m1; cd $O
echo "$k: gone $(comm -23 $k.m0 $k.m1 | wc -l), of these not lambdas: $(comm -23 $k.m0 $k.m1 | grep -vc 'lambda\$')" || true
echo "new, not lambdas:"; comm -13 $k.m0 $k.m1 | grep -v 'Lambda\$\|lambda\$' | head -5 || true; cd "$SP"; done
python3 dexic.py bio2/core-oj-hostdex.jar bio2/core-libart-hostdex.jar; ls -l bio2/*.jar; unzip -l bio2/core-oj-hostdex.jar | tail -1; unzip -l $O/core-oj.old.jar | tail -1; unzip -tq bio2/core-libart-hostdex.jar
