; /loop and the cron_* tools (tasks_loop.rs): prompts that come back on a schedule while the
; session is open. Calendar schedules run on the local clock (TZ or /etc/localtime).
%include "src/context.inc"
%include "src/agent.inc"


MAX_JOBS equ 64
DAY_MS   equ 86400000

struc JOB
    .seq      resq 1                ; N of "cron-N"
    .name     resb STR_size
    .raw      resb STR_size         ; the schedule as given
    .prompt   resb STR_size
    .enabled  resq 1
    .runs     resq 1
    .max      resq 1                ; 0 = no cap
    .next     resq 1                ; ms
    .every    resq 1                ; interval in ms, 0 = calendar
    .minutes  resq 1                ; bit masks of the five cron fields
    .hours    resq 1
    .doms     resq 1
    .months   resq 1
    .dows     resq 1
    .either   resq 1                ; neither day field starts with "*"
endstruc

section .bss
alignb 8
jobs:       resb JOB_size * MAX_JOBS
njobs:      resq 1
next_seq:   resq 1
timer:      resq 1
new_job:    resb JOB_size
err:        resb BUF_size
out_:       resb BUF_size
tmp:        resb BUF_size
joined:     resb BUF_size           ; the prompt of a calendar /loop
tz_arena:   resb ARENA_size
tz_data:    resb STR_size
tz_loaded:  resq 1
civil:      resb CIVIL_size

section .rodata
tz_env:   db "TZ"
zoneinfo: db "/usr/share/zoneinfo/"
zoneinfo_len equ $ - zoneinfo

section .text

; ---- the local clock ----

; be32: a big-endian signed number.  in rdi     out rax
PRIV be32
    mov eax, [rdi]
    bswap eax
    movsxd rax, eax
    ret

; tz_load: the rules of the local zone (TZif); none when they cannot be read
PRIV tz_load
    ENTER
    cmp qword [tz_loaded], 0
    jne .out
    mov qword [tz_loaded], 1
    lea rdi, [tz_env]
    mov esi, 2
    call env_get
    test rax, rax
    jz .system
    test rdx, rdx
    jz .out                         ; TZ set to nothing is UTC
    cmp byte [rax], ':'
    jne .named
    inc rax
    dec rdx
.named:
    mov r12, rax
    mov r13, rdx
    mov qword [tmp + BUF.len], 0
    cmp byte [r12], '/'
    je .path
    lea rdi, [tmp]
    lea rsi, [zoneinfo]
    mov edx, zoneinfo_len
    call buf_append
.path:
    lea rdi, [tmp]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    mov rsi, [tmp + BUF.ptr]
    mov rdx, [tmp + BUF.len]
    jmp .read
.system:
    LSTR rsi, rdx, "/etc/localtime"
.read:
    lea rdi, [tz_arena]
    mov ecx, 1 << 20
    call file_read
    test rax, rax
    js .out
    cmp rdx, 44
    jb .out
    cmp dword [rax], "TZif"
    jne .out
    mov [tz_data + STR.ptr], rax
    mov [tz_data + STR.len], rdx
.out:
    LEAVE

; tz_offset: what to add to UTC to get local time.  in rdi = ms     out rax = ms
; Reads the first (32-bit) part of the zone file.
PRIV tz_offset
    ENTER
    mov rax, rdi
    cqo
    mov rcx, 1000
    idiv rcx
    mov r15, rax                    ; seconds
    call tz_load
    mov r12, [tz_data + STR.ptr]
    test r12, r12
    jz .none
    lea rdi, [r12 + 32]
    call be32
    mov r13, rax                    ; transitions
    lea rdi, [r12 + 36]
    call be32
    mov r14, rax                    ; types
    ; the header, the times, their types, then 6 bytes per type
    test r14, r14
    jle .none
    test r13, r13
    js .none
    imul rax, r13, 5
    imul rcx, r14, 6
    lea rax, [rax + rcx + 44]
    cmp rax, [tz_data + STR.len]
    ja .none
    xor ebx, ebx                    ; type in force: the first
    xor ecx, ecx
.transition:
    cmp rcx, r13
    jae .found
    lea rdi, [r12 + 44 + rcx * 4]
    call be32
    cmp rax, r15
    jg .found
    lea rax, [r12 + 44]
    lea rax, [rax + r13 * 4]
    movzx ebx, byte [rax + rcx]
    inc rcx
    jmp .transition
.found:
    cmp rbx, r14
    jae .none
    imul rax, r13, 5
    imul rbx, rbx, 6
    lea rdi, [r12 + rax + 44]
    add rdi, rbx
    call be32
    imul rax, rax, 1000
    LEAVE
.none:
    xor eax, eax
    LEAVE

; next_in_utc: the next matching minute after a time, reading the fields as UTC
; in  rdi = JOB*, rsi = after (ms)     out rax = ms
PRIV next_in_utc
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    mov rax, rsi
    cqo
    mov rcx, 60000
    idiv rcx
    inc rax
    imul r14, rax, 60000            ; the candidate
    mov r15d, 40000                 ; steps: more than 28 years of days
.try:
    dec r15
    jz .never
    mov rdi, r14
    lea rsi, [civil]
    call time_civil
    mov rax, [civil + CIVIL.month]
    bt [r12 + JOB.months], rax
    jnc .next_day
    mov rax, [civil + CIVIL.day]
    bt [r12 + JOB.doms], rax
    setc bl
    mov rax, [civil + CIVIL.weekday]
    bt [r12 + JOB.dows], rax
    setc cl
    cmp qword [r12 + JOB.either], 0
    je .both
    or bl, cl
    jmp .day
.both:
    and bl, cl
.day:
    test bl, bl
    jz .next_day
    mov rax, [civil + CIVIL.hour]
    bt [r12 + JOB.hours], rax
    jnc .next_hour
    mov rax, [civil + CIVIL.minute]
    bt [r12 + JOB.minutes], rax
    jnc .next_minute
    mov rax, r14
    LEAVE
.next_day:
    mov rax, r14
    cqo
    mov rcx, DAY_MS
    idiv rcx
    inc rax
    imul r14, rax, DAY_MS
    jmp .try
.next_hour:
    mov rax, r14
    cqo
    mov rcx, 3600000
    idiv rcx
    inc rax
    imul r14, rax, 3600000
    inc r15
    jmp .try
.next_minute:
    add r14, 60000
    inc r15
    jmp .try
.never:
    lea rax, [r13 + 60000]
    LEAVE

; next_fire: when a job is due after a time.  in rdi = JOB*, rsi = now (ms)    out rax
PRIV next_fire
    ENTER
    mov r12, rdi
    mov r13, rsi
    cmp qword [r12 + JOB.every], 0
    je .calendar
    lea rax, [r13]
    add rax, [r12 + JOB.every]
    LEAVE
.calendar:
    mov rdi, r13
    call tz_offset
    mov r14, rax
    mov rdi, r12
    lea rsi, [r13 + r14]
    call next_in_utc
    sub rax, r14
    mov r15, rax
    ; the clocks may have changed in between
    mov rdi, rax
    call tz_offset
    cmp rax, r14
    je .done
    mov rbx, rax
    mov rdi, r12
    lea rsi, [r13 + r14]
    call next_in_utc
    sub rax, rbx
    cmp rax, r13
    jg .out
.done:
    mov rax, r15
.out:
    LEAVE

; ---- schedules ----

PRIV fail                           ; in rdi = message text in `err`: rax = -1
    mov rax, -1
    ret

%macro SAY 1+
    mov qword [err + BUF.len], 0
    lea rax, [err]
    BFMT rax, %1
    mov rax, -1
%endmacro

; cj_parse_interval: "30s", "5m".  in rdi, rsi = text    out rax = ms, or 0
FUNC cj_parse_interval
    ENTER
    call str_trim
    mov r12, rax
    mov r13, rdx
    cmp r13, 2
    jb .no
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    mov rsi, r12
    mov rdx, r13
    call str_lower
    mov r12, [tmp + BUF.ptr]
    mov r13, [tmp + BUF.len]
    mov al, [r12 + r13 - 1]
    dec r13
    mov ebx, 60000
    cmp al, 'm'
    je .number
    mov ebx, 3600000
    cmp al, 'h'
    je .number
    mov ebx, DAY_MS
    cmp al, 'd'
    je .number
    mov ebx, 1000
    cmp al, 's'
    jne .no
    cmp byte [r12 + r13 - 1], 'm'
    jne .number
    mov ebx, 1
    dec r13
.number:
    mov rdi, r12
    mov rsi, r13
    call str_to_u64
    test edx, edx
    jz .no
    mul rbx
    test rdx, rdx
    jnz .no
    LEAVE
.no:
    xor eax, eax
    LEAVE

; small_number: a number of a cron field.  in rdi, rsi = text, rdx = min, rcx = max
; out rax = value, or -1 with `err` set
PRIV small_number
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    call str_to_u64
    test edx, edx
    jz .invalid
    cmp rax, 255
    ja .invalid
    cmp rax, r14
    jb .range
    cmp rax, r15
    ja .range
    LEAVE
.invalid:
    SAY "Invalid cron number `%s`", r12, r13
    LEAVE
.range:
    SAY "Cron value `%u` out of range %u..=%u", rax, r14, r15
    LEAVE

; field: one of the five cron fields into a bit mask.
; in  rdi, rsi = field, rdx = min, rcx = max (7 means: day of week)     out rax = mask or -1
PRIV field
    ENTER 80
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov r14, rdx                    ; min
    mov r15, rcx                    ; max
    xor ebx, ebx                    ; mask
    mov r12, rdi                    ; part
    mov r13, rsi                    ; rest of the field
.part:
    mov rdi, r12
    mov rsi, r13
    mov edx, ','
    call str_find_byte
    mov rcx, r13
    test rax, rax
    js .last
    mov rcx, rax
.last:
    mov [L(16)], rcx                ; length of the part
    mov rdi, r12
    mov rsi, rcx
    call str_trim
    test rdx, rdx
    jz .empty
    mov [L(24)], rax                ; part
    mov [L(32)], rdx
    mov qword [L(40)], 1            ; step
    mov [L(48)], rdx                ; length of the range
    mov qword [L(56)], 0            ; a step was given
    mov rdi, rax
    mov rsi, rdx
    mov edx, '/'
    call str_find_byte
    test rax, rax
    js .range
    mov [L(48)], rax
    mov qword [L(56)], 1
    mov rdi, [L(24)]
    lea rdi, [rdi + rax + 1]
    mov rsi, [L(32)]
    sub rsi, rax
    dec rsi
    mov [L(64)], rdi
    mov [L(72)], rsi
    call str_to_u64
    test edx, edx
    jz .bad_step
    test rax, rax
    jz .bad_step
    cmp rax, 255
    ja .bad_step
    mov [L(40)], rax
.range:
    mov rdi, [L(24)]
    cmp qword [L(48)], 1
    jne .not_star
    cmp byte [rdi], '*'
    jne .not_star
    mov r8, r14
    mov r9, r15
    cmp r15, 7
    jne .walk
    mov r9d, 6
    jmp .walk
.not_star:
    mov rsi, [L(48)]
    mov edx, '-'
    call str_find_byte
    test rax, rax
    js .single
    mov [L(64)], rax
    mov rdi, [L(24)]
    mov rsi, rax
    mov rdx, r14
    mov rcx, r15
    call small_number
    test rax, rax
    js .out
    mov [L(72)], rax
    mov rax, [L(64)]
    mov rdi, [L(24)]
    lea rdi, [rdi + rax + 1]
    mov rsi, [L(48)]
    sub rsi, rax
    dec rsi
    mov rdx, r14
    mov rcx, r15
    call small_number
    test rax, rax
    js .out
    mov r9, rax
    mov r8, [L(72)]
    cmp r8, r9
    jbe .walk
    SAY "Invalid cron range `%s`", qword [L(24)], qword [L(48)]
    jmp .out
.single:
    mov rdi, [L(24)]
    mov rsi, [L(48)]
    mov rdx, r14
    mov rcx, r15
    call small_number
    test rax, rax
    js .out
    mov r8, rax
    mov r9, rax
    cmp qword [L(56)], 0
    je .walk
    mov r9, r15
    cmp r15, 7
    jne .walk
    mov r9d, 6
.walk:
    cmp r8, r9
    ja .next
    mov rax, r8
    cmp r15, 7
    jne .set
    cmp rax, 7
    jne .set
    xor eax, eax
.set:
    bts rbx, rax
    add r8, [L(40)]
    jmp .walk
.next:
    mov rcx, [L(16)]
    cmp rcx, r13
    jae .done
    inc rcx
    add r12, rcx
    sub r13, rcx
    jmp .part
.done:
    test rbx, rbx
    jz .none
    mov rax, rbx
    jmp .out
.empty:
    SAY "Empty segment in cron field `%s`", qword [L(0)], qword [L(8)]
    jmp .out
.bad_step:
    SAY "Invalid cron step `%s` in `%s`", qword [L(64)], qword [L(72)], qword [L(0)], qword [L(8)]
    jmp .out
.none:
    SAY "Cron field `%s` matched no values", qword [L(0)], qword [L(8)]
.out:
    LEAVE

; words: split at white space.  in rdi, rsi = text, rdx = STR[6] to fill
; out rax = number of words (at most 6; the sixth is the rest of the text)
PRIV words
    xor eax, eax
    xor ecx, ecx
.skip:
    cmp rcx, rsi
    jae .done
    cmp byte [rdi + rcx], ' '
    ja .word
    inc rcx
    jmp .skip
.word:
    lea r8, [rdi + rcx]
    mov r10, rax
    shl r10, 4
    mov [rdx + r10 + STR.ptr], r8
    cmp rax, 5
    je .rest
.more:
    cmp rcx, rsi
    jae .end
    cmp byte [rdi + rcx], ' '
    jbe .end
    inc rcx
    jmp .more
.rest:
    mov rcx, rsi
.end:
    lea r9, [rdi + rcx]
    sub r9, r8
    mov [rdx + r10 + STR.len], r9
    inc rax
    cmp rax, 6
    jb .skip
.done:
    ret

; parse: a schedule into new_job.  in rdi, rsi = text     out rax = 0, or -1 with `err` set
PRIV parse
    ENTER 128
    call str_trim
    mov r12, rax
    mov r13, rdx
    lea rdi, [new_job]
    mov esi, JOB_size
    call mem_zero
    test r13, r13
    jz .empty
    mov rdi, r12
    mov rsi, r13
    call cj_parse_interval
    test rax, rax
    jz .calendar
    cmp rax, 5000
    jb .fast
    mov [new_job + JOB.every], rax
    xor eax, eax
    LEAVE
.calendar:
    mov rdi, r12
    mov rsi, r13
    lea rdx, [L(0)]
    call words
    cmp rax, 5
    jne .invalid
%macro FIELDN 4                     ; index, min, max, member
    mov rdi, [L(%1 * 16)]
    mov rsi, [L(%1 * 16 + 8)]
    mov edx, %2
    mov ecx, %3
    call field
    cmp rax, -1
    je .out
    mov [new_job + %4], rax
%endmacro
    FIELDN 0, 0, 59, JOB.minutes
    FIELDN 1, 0, 23, JOB.hours
    FIELDN 2, 1, 31, JOB.doms
    FIELDN 3, 1, 12, JOB.months
    FIELDN 4, 0, 7, JOB.dows
    mov rax, [L(32)]
    cmp byte [rax], '*'
    je .dates
    mov rax, [L(64)]
    cmp byte [rax], '*'
    je .dates
    mov qword [new_job + JOB.either], 1
    jmp .good
.dates:
    ; some month must have one of the days (February has 29 at most)
    mov ecx, 1
.month:
    cmp ecx, 12
    ja .impossible
    bt [new_job + JOB.months], rcx
    jnc .month_next
    mov eax, 31
    cmp ecx, 2
    jne .thirty
    mov eax, 29
    jmp .check
.thirty:
    mov edx, 1 << 4 | 1 << 6 | 1 << 9 | 1 << 11
    bt edx, ecx
    jnc .check
    mov eax, 30
.check:
    mov edx, 2
    mov r8, [new_job + JOB.doms]
.days:
    cmp edx, eax
    ja .try_one
    inc edx
    jmp .days
.try_one:
    ; the lowest day wanted is within the month
    bsf rdx, r8
    cmp edx, eax
    jbe .good
.month_next:
    inc ecx
    jmp .month
.good:
    xor eax, eax
    LEAVE
.fast:
    SAY "Minimum loop interval is 5s"
    LEAVE
.empty:
    SAY "Schedule cannot be empty (use e.g. `5m`, `30s`, `2h`, or `*/5 * * * *`)"
    LEAVE
.invalid:
    SAY "Invalid schedule `%s`: use an interval like `5m`/`30s`/`2h` or a 5-field cron expression like `*/5 * * * *`", r12, r13
    LEAVE
.impossible:
    SAY "Cron expression `%s` matches no valid calendar date", r12, r13
.out:
    LEAVE

; ---- the jobs ----

PRIV job_at                         ; in rdi = index    out rax = JOB*
    imul rax, rdi, JOB_size
    lea rdx, [jobs]
    add rax, rdx
    ret

PRIV keep                           ; in rdi = STR*, rsi, rdx = text: copy it for good
    ENTER
    mov r12, rdi
    lea rdi, [arena_perm]
    call arena_dup
    mov [r12 + STR.ptr], rax
    mov [r12 + STR.len], rdx
    LEAVE

; find: the job with an id "cron-N".  in rdi, rsi = id     out rax = index or -1
PRIV find
    ENTER
    mov r12, rdi
    mov r13, rsi
    LSTR rdx, rcx, "cron-"
    call str_starts
    test eax, eax
    jz .no
    lea rdi, [r12 + 5]
    lea rsi, [r13 - 5]
    call str_to_u64
    test edx, edx
    jz .no
    mov r12, rax
    xor ebx, ebx
.job:
    cmp rbx, [njobs]
    jae .no
    mov rdi, rbx
    call job_at
    cmp [rax + JOB.seq], r12
    je .found
    inc rbx
    jmp .job
.found:
    mov rax, rbx
    LEAVE
.no:
    mov rax, -1
    LEAVE

PRIV drop                           ; in rdi = index
    ENTER
    mov r12, rdi
    call job_at
    mov rdi, rax
    lea rsi, [rax + JOB_size]
    dec qword [njobs]
    mov rdx, [njobs]
    sub rdx, r12
    imul rdx, rdx, JOB_size
    call mem_move
    LEAVE

; create: add a job.  in rdi, rsi = schedule, rdx, rcx = prompt, r8, r9 = name or 0,
; stack-free: max_runs in `new_max`   out rax = JOB*, rdx = the time it was made at, or
; rax = 0 with `err` set
PRIV create
    ENTER 48
    mov r12, rdi
    mov r13, rsi
    mov [L(16)], r8
    mov [L(24)], r9
    mov rdi, rdx
    mov rsi, rcx
    call str_trim
    mov r14, rax
    mov r15, rdx
    test r15, r15
    jz .no_prompt
    mov rdi, r12
    mov rsi, r13
    call parse
    test rax, rax
    jnz .none
    cmp qword [njobs], MAX_JOBS
    jae .full
    mov rdi, r12
    mov rsi, r13
    call str_trim
    mov rsi, rax
    lea rdi, [new_job + JOB.raw]
    call keep
    lea rdi, [new_job + JOB.prompt]
    mov rsi, r14
    mov rdx, r15
    call keep
    cmp qword [L(16)], 0
    je .unnamed
    mov rdi, [L(16)]
    mov rsi, [L(24)]
    call str_trim
    test rdx, rdx
    jz .unnamed
    lea rdi, [new_job + JOB.name]
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    call keep
.unnamed:
    inc qword [next_seq]
    mov rax, [next_seq]
    mov [new_job + JOB.seq], rax
    mov qword [new_job + JOB.enabled], 1
    call time_now_ms
    mov [L(32)], rax
    mov rsi, rax
    lea rdi, [new_job]
    call next_fire
    mov [new_job + JOB.next], rax
    mov rdi, [njobs]
    call job_at
    mov r12, rax
    mov rdi, rax
    lea rsi, [new_job]
    mov edx, JOB_size
    call mem_copy
    inc qword [njobs]
    mov rax, r12
    mov rdx, [L(32)]
    LEAVE
.no_prompt:
    SAY "Scheduled prompt cannot be empty"
    jmp .none
.full:
    SAY "Too many scheduled jobs"
.none:
    xor eax, eax
    LEAVE

; relative: "in 5m", "3s ago".  in rdi = BUF*, rsi = target, rdx = now
PRIV relative
    ENTER 16
    mov r12, rdi
    mov rax, rsi
    xor r14d, r14d                  ; past
    sub rax, rdx
    jge .size
    neg rax
    mov r14d, 1
.size:
    xor edx, edx
    mov ecx, 1000
    div rcx
    mov r13, rax                    ; seconds
    test r14, r14
    jnz .text
    mov rdi, r12
    LSTR rsi, rdx, "in "
    call buf_append
.text:
    mov rax, r13
    cmp rax, 60
    jae .minutes
    BFMT r12, "%us", rax
    jmp .ago
.minutes:
    xor edx, edx
    cmp r13, 3600
    jae .hours
    mov ecx, 60
    div rcx
    BFMT r12, "%um", rax
    jmp .ago
.hours:
    mov rax, r13
    cmp rax, 86400
    jae .days
    mov ecx, 3600
    div rcx
    mov rbx, rax
    mov rax, rdx
    xor edx, edx
    mov ecx, 60
    div rcx
    BFMT r12, "%uh %um", rbx, rax
    jmp .ago
.days:
    mov ecx, 86400
    div rcx
    mov rbx, rax
    mov rax, rdx
    xor edx, edx
    mov ecx, 3600
    div rcx
    BFMT r12, "%ud %uh", rbx, rax
.ago:
    test r14, r14
    jz .out
    mov rdi, r12
    LSTR rsi, rdx, " ago"
    call buf_append
.out:
    LEAVE

; list: format_list.  in rdi = BUF*
PRIV list
    ENTER 64
    mov r12, rdi
    cmp qword [njobs], 0
    jne .some
    LSTR rsi, rdx, "Nothing is scheduled. Add one with /loop 30m <prompt>."
    call buf_append
    jmp .out
.some:
    BFMT r12, "Active loops (%u):", qword [njobs]
    call time_now_ms
    mov r15, rax
    xor ebx, ebx
.job:
    cmp rbx, [njobs]
    jae .out
    mov rdi, rbx
    call job_at
    mov r13, rax
    BFMT r12, "%c  • cron-%u", 10, qword [r13 + JOB.seq]
    cmp qword [r13 + JOB.name + STR.len], 0
    je .unnamed
    BFMT r12, " (%s)", qword [r13 + JOB.name + STR.ptr], qword [r13 + JOB.name + STR.len]
.unnamed:
    LSTR rax, rcx, "active"
    cmp qword [r13 + JOB.enabled], 0
    jne .state
    LSTR rax, rcx, "paused"
.state:
    mov [L(0)], rax
    mov [L(8)], rcx
    BFMT r12, " [%s · %s · runs %u", qword [r13 + JOB.raw + STR.ptr], qword [r13 + JOB.raw + STR.len], qword [L(0)], qword [L(8)], qword [r13 + JOB.runs]
    cmp qword [r13 + JOB.max], 0
    je .open
    BFMT r12, "/%u", qword [r13 + JOB.max]
.open:
    mov rax, [r13 + JOB.next]
    sub rax, r15
    jge .ahead
    xor eax, eax
.ahead:
    xor edx, edx
    mov ecx, 1000
    div rcx
    BFMT r12, " · next in %us]: %s", rax, qword [r13 + JOB.prompt + STR.ptr], qword [r13 + JOB.prompt + STR.len]
    inc rbx
    jmp .job
.out:
    LEAVE

; delete: "all" or an id.  in rdi, rsi = target     out rax = number removed, or -1
PRIV delete
    ENTER
    mov r12, rdi
    mov r13, rsi
    LSTR rdx, rcx, "all"
    call str_eq_ci
    test eax, eax
    jz .one
    mov rax, [njobs]
    mov qword [njobs], 0
    LEAVE
.one:
    mov rdi, r12
    mov rsi, r13
    call find
    test rax, rax
    js .missing
    mov rdi, rax
    call drop
    mov eax, 1
    LEAVE
.missing:
    SAY "Cron job `%s` not found", r12, r13
    LEAVE

; ---- the clock ----

; arm: set the timer for the next job that is due. Only a terminal session fires jobs.
PRIV arm
    ENTER
    cmp qword [timer], 0
    je .none
    mov rdi, [timer]
    call loop_timer_del
    mov qword [timer], 0
.none:
    mov rdi, [ag_args]
    call args_interactive
    test eax, eax
    jz .out
    mov r12, -1
    xor ebx, ebx
.job:
    cmp rbx, [njobs]
    jae .set
    mov rdi, rbx
    call job_at
    inc rbx
    cmp qword [rax + JOB.enabled], 0
    je .job
    cmp [rax + JOB.next], r12
    cmovb r12, [rax + JOB.next]
    jmp .job
.set:
    cmp r12, -1
    je .out
    call time_now_ms
    sub r12, rax
    mov rax, r12
    mov ecx, 1000                   ; a due job waits this long for an idle session
    cmp rax, 0
    cmovle rax, rcx
    mov ecx, 3600000
    cmp rax, rcx
    cmovg rax, rcx
    mov rdi, rax
    lea rsi, [tick]
    xor edx, edx
    call loop_timer_add
    test rax, rax
    js .out
    mov [timer], rax
.out:
    LEAVE

; tick: submit the job that has waited longest, when nothing else runs
PRIV tick
    ENTER
    mov qword [timer], 0
    call agent_busy
    test eax, eax
    jnz .again
    call cc_busy
    test eax, eax
    jnz .again
    call time_now_ms
    mov r15, rax
    mov r12, -1                     ; the job
    mov r13, -1                     ; its time
    xor ebx, ebx
.job:
    cmp rbx, [njobs]
    jae .picked
    mov rdi, rbx
    call job_at
    cmp qword [rax + JOB.enabled], 0
    je .next
    cmp [rax + JOB.next], r15
    ja .next
    cmp [rax + JOB.next], r13
    jae .next
    mov r13, [rax + JOB.next]
    mov r12, rbx
.next:
    inc rbx
    jmp .job
.picked:
    cmp r12, -1
    je .arm
    mov rdi, r12
    call job_at
    mov r14, rax
    mov qword [out_ + BUF.len], 0
    lea rax, [out_]
    BFMT rax, "[loop cron-%u] %s", qword [r14 + JOB.seq], qword [r14 + JOB.prompt + STR.ptr], qword [r14 + JOB.prompt + STR.len]
    inc qword [r14 + JOB.runs]
    mov rax, [r14 + JOB.max]
    test rax, rax
    jz .later
    cmp [r14 + JOB.runs], rax
    jb .later
    mov rdi, r12
    call drop
    jmp .submit
.later:
    mov rdi, r14
    mov rsi, r15
    call next_fire
    mov [r14 + JOB.next], rax
.submit:
    mov rdi, [out_ + BUF.ptr]
    mov rsi, [out_ + BUF.len]
    xor edx, edx
    call agent_prompt
.arm:
    call arm
    LEAVE
.again:
    mov edi, 1000
    lea rsi, [tick]
    xor edx, edx
    call loop_timer_add
    test rax, rax
    js .out
    mov [timer], rax
.out:
    LEAVE

; ---- /loop ----

; scheduled: "Loop cron-1 scheduled ..." and the tool's answer share the job's parts
; cj_command: /loop.  in rdi, rsi = arguments (trimmed), rdx = BUF*
; out rax = 0 / -E_MSG
FUNC cj_command
    ENTER 112
    mov r12, rdi
    mov r13, rsi
    mov rbx, rdx
    test r13, r13
    jz .list
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "list"
    call str_eq_ci
    test eax, eax
    jnz .list
%macro VERB 2
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, %1
    call str_starts
    test eax, eax
    mov r14d, %strlen(%1)
    jnz %2
%endmacro
    VERB "delete ", .delete
    VERB "stop ", .delete
    VERB "remove ", .delete
    VERB "pause ", .pause
    VERB "resume ", .resume
    ; <interval> <prompt> or <m> <h> <dom> <mon> <dow> <prompt>
    mov rdi, r12
    mov rsi, r13
    lea rdx, [L(0)]
    call words
    mov r15, rax
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    call cj_parse_interval
    test rax, rax
    jz .five
    cmp r15, 2
    jb .no_prompt
    mov rax, [L(16)]                ; the prompt: the rest of the text
    lea rdx, [r12 + r13]
    sub rdx, rax
    mov rcx, rdx
    mov rdx, rax
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    jmp .create
.five:
    cmp r15, 6
    jb .unparsed
    mov rsi, [L(64)]                ; through the fifth word
    add rsi, [L(72)]
    mov rdi, [L(0)]
    sub rsi, rdi
    mov [L(96)], rsi
    call parse
    test rax, rax
    jnz .unparsed
    ; the prompt's words joined with single spaces
    mov qword [joined + BUF.len], 0
    mov r14, [L(80)]
    lea r15, [r12 + r13]
    mov qword [L(104)], 0           ; a space is due
.join:
    cmp r14, r15
    jae .joined
    movzx esi, byte [r14]
    inc r14
    cmp esi, ' '
    ja .letter
    mov qword [L(104)], 1
    jmp .join
.letter:
    cmp qword [L(104)], 0
    je .put
    cmp qword [joined + BUF.len], 0
    je .put
    mov [L(104)], rsi
    lea rdi, [joined]
    mov esi, ' '
    call buf_byte
    mov rsi, [L(104)]
.put:
    mov qword [L(104)], 0
    lea rdi, [joined]
    call buf_byte
    jmp .join
.joined:
    mov rdi, [L(0)]
    mov rsi, [L(96)]
    mov rdx, [joined + BUF.ptr]
    mov rcx, [joined + BUF.len]
.create:
    xor r8d, r8d
    xor r9d, r9d
    call create
    test rax, rax
    jz .error
    mov r12, rax
    mov r13, rdx
    BFMT rbx, "Loop cron-%u scheduled [%s] (next ", qword [r12 + JOB.seq], qword [r12 + JOB.raw + STR.ptr], qword [r12 + JOB.raw + STR.len]
    mov rdx, r13                    ; the same time as in create: "in 5m", not "in 4m"
    mov rdi, rbx
    mov rsi, [r12 + JOB.next]
    call relative
    BFMT rbx, "): %s%cStop it in /panel > 4 Schedule > X.", qword [r12 + JOB.prompt + STR.ptr], qword [r12 + JOB.prompt + STR.len], 10
    call arm
    jmp .ok
.list:
    mov rdi, rbx
    call list
    jmp .ok
.delete:
    lea rdi, [r12 + r14]
    mov rsi, r13
    sub rsi, r14
    call str_trim
    mov rdi, rax
    mov rsi, rdx
    call delete
    test rax, rax
    js .error
    BFMT rbx, "Deleted %u loop job(s).", rax
    call arm
    jmp .ok
.pause:
    mov r15d, 0
    jmp .enable
.resume:
    mov r15d, 1
.enable:
    lea rdi, [r12 + r14]
    mov rsi, r13
    sub rsi, r14
    call str_trim
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    call find
    test rax, rax
    js .missing
    mov rdi, rax
    call job_at
    mov r14, rax
    mov [r14 + JOB.enabled], r15
    test r15, r15
    jz .said
    call time_now_ms
    mov rsi, rax
    mov rdi, r14
    call next_fire
    mov [r14 + JOB.next], rax
.said:
    LSTR rsi, rdx, "Paused "
    test r15, r15
    jz .verb
    LSTR rsi, rdx, "Resumed "
.verb:
    mov rdi, rbx
    call buf_append
    ; the job's name, else the first line of its prompt, without a closing dot
    mov r12, [r14 + JOB.name + STR.ptr]
    mov r13, [r14 + JOB.name + STR.len]
    test r13, r13
    jnz .dots
    mov r12, [r14 + JOB.prompt + STR.ptr]
    mov rdi, r12
    mov rsi, [r14 + JOB.prompt + STR.len]
    mov r13, rsi
    mov edx, 10
    call str_find_byte
    test rax, rax
    cmovns r13, rax
.dots:
    test r13, r13
    jz .dotted
    cmp byte [r12 + r13 - 1], '.'
    jne .dotted
    dec r13
    jmp .dots
.dotted:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call buf_append
    mov rdi, rbx
    mov esi, '.'
    call buf_byte
    call arm
    jmp .ok
.missing:
    SAY "Cron job `%s` not found", r12, r13
    jmp .error
.no_prompt:
    SAY "Missing prompt after loop interval (e.g. `/loop 5m check git status`)"
    jmp .error
.unparsed:
    SAY "Could not parse loop schedule from `%s`. Use `/loop 5m <prompt>` or `/loop */5 * * * * <prompt>`.", r12, r13
.error:
    ERRF "%s", qword [err + BUF.ptr], qword [err + BUF.len]
    jmp .out
.ok:
    xor eax, eax
.out:
    LEAVE

; ---- the cron tools ----

PRIV arg_text                       ; in rdi = args, rsi, rdx = key    out rax, rdx
    jmp json_get_str

%macro ARG 2
    mov rdi, %1
    LSTR rsi, rdx, %2
    call json_get_str
%endmacro

PRIV arg_max                        ; in rdi = args    out rax = max_runs, edx = 1 when given
    ENTER
    LSTR rsi, rdx, "max_runs"
    call json_get
    mov rdi, rax
    call json_i64
    test rax, rax
    jns .out
    xor edx, edx
.out:
    LEAVE

; cj_tool: run cron_create, cron_list, cron_update or cron_delete.  in rdi = TOOLCALL*
; out rax, rdx = text, rcx = 1 for an error
FUNC cj_tool
    ENTER 96
    mov r12, [rdi + TOOLCALL.args]
    mov r13, [rdi + TOOLCALL.name + STR.ptr]
    mov r14, [rdi + TOOLCALL.name + STR.len]
    mov qword [out_ + BUF.len], 0
    lea rbx, [out_]
    STREQ r13, r14, "cron_list"
    jz .create_q
    mov rdi, rbx
    call list
    jmp .ok
.create_q:
    STREQ r13, r14, "cron_create"
    jz .update_q
    ARG r12, "schedule"
    test rax, rax
    jz .need_schedule
    mov [L(0)], rax
    mov [L(8)], rdx
    ARG r12, "prompt"
    test rax, rax
    jz .need_prompt
    mov [L(16)], rax
    mov [L(24)], rdx
    ARG r12, "name"
    mov r8, rax
    mov r9, rdx
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    mov rdx, [L(16)]
    mov rcx, [L(24)]
    call create
    test rax, rax
    jz .error
    mov r15, rax
    mov r14, rdx
    mov rdi, r12
    call arg_max
    test edx, edx
    jz .created
    mov [r15 + JOB.max], rax
.created:
    BFMT rbx, "Scheduled cron-%u [%s] (next ", qword [r15 + JOB.seq], qword [r15 + JOB.raw + STR.ptr], qword [r15 + JOB.raw + STR.len]
    mov rdx, r14
    mov rdi, rbx
    mov rsi, [r15 + JOB.next]
    call relative
    BFMT rbx, "): %s", qword [r15 + JOB.prompt + STR.ptr], qword [r15 + JOB.prompt + STR.len]
    call arm
    jmp .ok
.update_q:
    STREQ r13, r14, "cron_update"
    jz .delete_q
    ARG r12, "id"
    test rax, rax
    jz .need_update_id
    mov [L(0)], rax
    mov [L(8)], rdx
    mov rdi, rax
    mov rsi, rdx
    call find
    test rax, rax
    js .missing
    mov rdi, rax
    call job_at
    mov r15, rax
    ARG r12, "prompt"
    mov [L(16)], rax
    mov [L(24)], rdx
    test rax, rax
    jz .schedule
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    test rdx, rdx
    jz .empty_prompt
    mov [L(16)], rax
    mov [L(24)], rdx
.schedule:
    ARG r12, "schedule"
    test rax, rax
    jz .apply
    mov [L(32)], rax
    mov [L(40)], rdx
    mov rdi, rax
    mov rsi, rdx
    call parse
    test rax, rax
    jnz .error
    mov rax, [new_job + JOB.every]
    mov [r15 + JOB.every], rax
    lea rdi, [r15 + JOB.minutes]
    lea rsi, [new_job + JOB.minutes]
    mov edx, JOB_size - JOB.minutes
    call mem_copy
    mov rdi, [L(32)]
    mov rsi, [L(40)]
    call str_trim
    mov rsi, rax
    lea rdi, [r15 + JOB.raw]
    call keep
    call time_now_ms
    mov rsi, rax
    mov rdi, r15
    call next_fire
    mov [r15 + JOB.next], rax
.apply:
    cmp qword [L(16)], 0
    je .enabled
    lea rdi, [r15 + JOB.prompt]
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    call keep
.enabled:
    JGET r12, "enabled"
    mov rdi, rax
    call json_type
    cmp eax, JT_BOOL
    jne .max
    JGET r12, "enabled"
    mov rdi, rax
    xor esi, esi
    call json_bool
    mov [r15 + JOB.enabled], rax
    test eax, eax
    jz .max
    call time_now_ms
    mov rsi, rax
    mov rdi, r15
    call next_fire
    mov [r15 + JOB.next], rax
.max:
    mov rdi, r12
    call arg_max
    test edx, edx
    jz .updated
    mov [r15 + JOB.max], rax
.updated:
    LSTR rax, rcx, "active"
    cmp qword [r15 + JOB.enabled], 0
    jne .state
    LSTR rax, rcx, "paused"
.state:
    mov [L(48)], rax
    mov [L(56)], rcx
    BFMT rbx, "Updated cron-%u [%s · %s]: %s", qword [r15 + JOB.seq], qword [r15 + JOB.raw + STR.ptr], qword [r15 + JOB.raw + STR.len], qword [L(48)], qword [L(56)], qword [r15 + JOB.prompt + STR.ptr], qword [r15 + JOB.prompt + STR.len]
    call arm
    jmp .ok
.delete_q:
    ARG r12, "id"
    test rax, rax
    jz .need_delete_id
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    call delete
    test rax, rax
    js .error
    BFMT rbx, "Deleted %u scheduled job(s) (`%s`).", rax, r12, r13
    call arm
    jmp .ok
%macro NEED 2
%1:
    SAY %2
    jmp .error
%endmacro
    NEED .need_schedule, "cron_create requires `schedule`"
    NEED .need_prompt, "cron_create requires `prompt`"
    NEED .need_update_id, "cron_update requires `id`"
    NEED .need_delete_id, "cron_delete requires `id`"
    NEED .empty_prompt, "Scheduled prompt cannot be empty"
.missing:
    SAY "Cron job `%s` not found", qword [L(0)], qword [L(8)]
.error:
    mov rax, [err + BUF.ptr]
    mov rdx, [err + BUF.len]
    mov ecx, 1
    LEAVE
.ok:
    mov rax, [out_ + BUF.ptr]
    mov rdx, [out_ + BUF.len]
    xor ecx, ecx
    LEAVE
