# pwsh -NoProfile -Command - 按交互输入读脚本：跨行的块结束后要跟一个空行才算说完，
# 否则从那个块起整段被静默丢弃，退出码还是 0。
# 读两遍同一文件：第一遍按行数花括号深度，记下多行块收尾的行；第二遍原样输出，
# 在这些行后面缺空行的地方补一个。修正了几处在 stderr 上报一句。
# here-string（@' 与 @"）的正文是字面文本，里面的花括号不数。数了会在它正文里补空行，
# 送出去的内容就被改掉；括号不配对的还会让深度从此错位，后面的块一个都补不上。
FNR == NR {
    s = $0
    sub(/\r$/, "", s)
    if (inhere) {
        if (s ~ /^[[:space:]]*['"]@/)
            inhere = 0
        total = FNR
        next
    }
    # @ 前面不能是标识符字符或同种引号，'abc@' 这样的普通字符串不算开头。
    if (s ~ /[^A-Za-z0-9_']@'[ \t]*$/ || s ~ /[^A-Za-z0-9_"]@"[ \t]*$/) {
        inhere = 1
        sub(/@.[ \t]*$/, "", s)
    }
    gsub(/'[^']*'/, "", s)
    gsub(/"[^"]*"/, "", s)
    gsub(/#.*$/, "", s)
    o = s
    no = gsub(/\{/, "", o)
    c = s
    nc = gsub(/\}/, "", c)
    before = depth
    depth += no - nc
    if (before > 0 && depth <= 0)
        closed[FNR] = 1
    if (depth < 0)
        depth = 0
    total = FNR
    next
}
{
    print
    if (closed[FNR] && FNR < total) {
        getline nxt
        if (nxt ~ /^[[:space:]]*$/) {
            print nxt
        } else {
            print ""
            print nxt
            fixed++
        }
    }
}
END {
    if (fixed)
        printf "dev: 补了 %d 处空行。stdin 模式下多行块后面要空一行，否则从那里起整段被丢弃\n", fixed > "/dev/stderr"
}
