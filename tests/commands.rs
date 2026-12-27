//! Runs the program on the output of real commands.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const DOCKER_PS: &str = "\
CONTAINER ID   IMAGE          COMMAND                  CREATED        STATUS                     PORTS                    NAMES
5f2c1d0a9b8e   postgres:17    \"docker-entrypoint.s…\"   3 weeks ago    Up 3 days                  0.0.0.0:5432->5432/tcp   shop-db
c71e4b6d2a90   shop/api:2.1   \"node server.js\"         2 hours ago    Exited (1) 2 minutes ago                            shop-api
";

const KUBECTL_PODS: &str = "\
NAMESPACE     NAME                       READY   STATUS             RESTARTS      AGE
kube-system   coredns-6d4b75cb6d-7xk2p   1/1     Running            0             41d
shop          api-7d9f8c6b5-zt8wn        0/1     CrashLoopBackOff   5 (32s ago)   3d2h
shop          ledger-0                   1/1     Running            0             19h
";

const KUBECTL_GET_ALL: &str = "\
NAME        READY   STATUS
pod/api-0   1/1     Running

NAME          TYPE        CLUSTER-IP
service/api   ClusterIP   10.0.0.7
";

/// A long value in VSZ pushes the ones after it.
const PS_AUX: &str = "\
USER         PID %CPU %MEM    VSZ   RSS TTY      STAT START   TIME COMMAND
root           1  0.0  0.0   2480  1120 ?        Ss   10:02   0:00 sleep infinity
postgres      71  0.3  1.2 1187245672 98312 ?    Ssl  10:02   1:14 postgres: writer process
www           93 12.5  0.4 412040 36100 pts/0    R+   10:05   0:09 nginx: worker process
";

const DF: &str = "\
Filesystem      Size  Used Avail Use% Mounted on
overlay        1007G   20G  937G   3% /
tmpfs            64M     0   64M   0% /dev
/dev/vda1        59G   52G  4.1G  93% /mnt/my disk
";

const DF_SPANISH: &str = "\
S.ficheros     Tamaño Usados  Disp Uso% Montado en
/dev/vda1        1,8T   200G  1,6T  12% /media/Copia de seguridad
/dev/vdb1         50G    46G  4,0G  92% /
tmpfs            1,0G      0  1,0G   0% /dev/shm
";

/// `df -B "'1"` in French: a no-break space between the groups of digits.
const DF_FRENCH: &str = "\
Sys. de fichiers    blocs de 1B       Utilisé     Disponible Uti% Monté sur
/dev/vda1        53\u{202f}687\u{202f}091\u{202f}200 5\u{202f}368\u{202f}709\u{202f}120 48\u{202f}318\u{202f}382\u{202f}080  10% /
tmpfs                67\u{202f}108\u{202f}864             0     67\u{202f}108\u{202f}864   0% /dev
";

const FREE: &str = r"               total        used        free      shared  buff/cache   available
Mem:         8025424     1479776     3217684       25320     3556308     6545648
Swap:        1048572       43560     1005012
";

const NETSTAT: &str = "\
Active Internet connections (w/o servers)
Proto Recv-Q Send-Q Local Address           Foreign Address         State
tcp        0      0 10.0.0.5:22             10.0.0.9:51234          ESTABLISHED
udp        0      0 10.0.0.5:68             10.0.0.1:67
";

const PSQL: &str = r" id |    name     | city
----+-------------+-------
  1 | Ana Núñez   | Vigo
  2 | Leo         |
(2 rows)
";

fn run(input: &str, arguments: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_bycol"))
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The program may end before it reads anything, for example with a wrong option.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

fn output(input: &str, arguments: &[&str]) -> String {
    let output = run(input, arguments);
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{errors}");
    assert_eq!(errors, "");
    String::from_utf8(output.stdout).unwrap()
}

/// The rows, and the warning about them.
fn output_with_warning(input: &str, arguments: &[&str]) -> (String, String) {
    let output = run(input, arguments);
    assert!(output.status.success());
    (String::from_utf8(output.stdout).unwrap(), String::from_utf8(output.stderr).unwrap())
}

fn failure(input: &str, arguments: &[&str]) -> String {
    let output = run(input, arguments);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn several_columns_are_a_table() {
    let table = output(DOCKER_PS, &["names", "status"]);
    assert_eq!(table, "NAMES     STATUS\nshop-db   Up 3 days\nshop-api  Exited (1) 2 minutes ago\n");
}

#[test]
fn one_column_is_only_its_values() {
    assert_eq!(output(DOCKER_PS, &["container-id", "-w", "status~exited"]), "c71e4b6d2a90\n");
    assert_eq!(output(DOCKER_PS, &["names", "--header"]), "NAMES\nshop-db\nshop-api\n");
}

#[test]
fn an_empty_cell_does_not_move_the_next_ones() {
    assert_eq!(output(DOCKER_PS, &["ports", "names", "--tsv", "--no-header"]).lines().nth(1), Some("\tshop-api"));
}

#[test]
fn a_header_without_rows_gives_nothing() {
    let header = DOCKER_PS.lines().next().unwrap();
    assert_eq!(output(header, &["container id"]), "");
    assert_eq!(output(header, &["--json"]), "[]\n");
}

#[test]
fn a_note_in_a_cell_stays_in_it() {
    let table = output(KUBECTL_PODS, &["name", "restarts", "age", "-w", "restarts>0"]);
    assert_eq!(table, "NAME                 RESTARTS     AGE\napi-7d9f8c6b5-zt8wn  5 (32s ago)  3d2h\n");
}

#[test]
fn conditions_add_up() {
    assert_eq!(output(KUBECTL_PODS, &["name", "-w", "status=running", "-w", "age<1d"]), "ledger-0\n");
}

#[test]
fn a_long_value_does_not_break_its_row() {
    let table = output(PS_AUX, &["pid,vsz,rss,tty,command", "--tsv", "--no-header"]);
    let lines: Vec<&str> = table.lines().collect();
    assert_eq!(lines[1], "71\t1187245672\t98312\t?\tpostgres: writer process");
    assert_eq!(lines[2], "93\t412040\t36100\tpts/0\tnginx: worker process");
}

#[test]
fn the_last_column_can_have_spaces() {
    assert_eq!(output(DF, &["mounted", "-w", "use%>90"]), "/mnt/my disk\n");
    assert_eq!(output(DF, &["filesystem", "-w", "size<1G"]), "tmpfs\n");
}

#[test]
fn sizes_with_a_decimal_comma_are_compared() {
    assert_eq!(output(DF_SPANISH, &["montado", "-w", "tamaño>100G"]), "/media/Copia de seguridad\n");
    assert_eq!(output(DF_SPANISH, &["montado", "-w", "disp<=1,5G"]), "/dev/shm\n");
}

#[test]
fn a_no_break_space_does_not_split_a_number() {
    assert_eq!(output(DF_FRENCH, &["monté", "-w", "utilisé>1000000"]), "/\n");
    assert_eq!(output(DF_FRENCH, &["blocs", "-w", "monté=/dev"]), "67\u{202f}108\u{202f}864\n");
}

#[test]
fn a_comma_between_thousands_is_not_a_decimal_comma() {
    let files = "NAME    SIZE\nold     1,024\nnew     12,345\nempty   512\n";
    assert_eq!(output(files, &["name", "-w", "size>600"]), "old\nnew\n");
}

#[test]
fn values_that_cannot_be_compared_are_reported_once_for_each_column() {
    let images = "NAME   SIZE    AGE\nweb    1.2GB   3d\ndb     N/A     5d\nold    N/A     2d\nnone   -       1d\n";
    let (names, warning) = output_with_warning(images, &["name", "-w", "size>1GB", "-w", "size<9GB", "-w", "age>1h"]);
    assert_eq!(names, "web\n");
    assert_eq!(warning, "bycol: 2 rows are left out, because their SIZE cannot be compared, such as 'N/A'\n");
}

#[test]
fn a_column_without_a_name_is_kept() {
    assert_eq!(output(FREE, &["1", "available", "--csv"]), ",available\nMem:,6545648\nSwap:,\n");
}

#[test]
fn a_size_with_a_space_before_its_unit_is_one_value() {
    let ceph = "\
CLASS    SIZE   AVAIL     USED  RAW USED  %RAW USED
hdd    32 GiB  23 GiB  9.1 GiB   9.1 GiB      28.40
ssd    16 GiB  15 GiB  1.0 GiB   1.0 GiB       6.25
";
    let columns = output(ceph, &["class", "raw used", "%raw used", "-w", "avail>20GiB", "--csv"]);
    assert_eq!(columns, "CLASS,RAW USED,%RAW USED\nhdd,9.1 GiB,28.40\n");
}

#[test]
fn a_value_with_a_space_under_the_one_of_its_name_is_not_cut() {
    // `Running 5 hours` and `/bin/sh -c` have their first space where `CURRENT STATE` and `CREATED BY` have it.
    let tasks = "\
NAME       IMAGE        NODE      DESIRED STATE  CURRENT STATE
redis.1    redis:7.4.1  manager1  Running        Running 5 hours
redis.6    redis:7.4.1  manager1  Running        Running 29 seconds
";
    let columns = output(tasks, &["name", "desired state", "current state", "--csv"]);
    let expected = "\
NAME,DESIRED STATE,CURRENT STATE
redis.1,Running,Running 5 hours
redis.6,Running,Running 29 seconds
";
    assert_eq!(columns, expected);
    let old_tasks = "\
ID             NAME          NODE      DESIRED STATE   CURRENT STATE            ERROR
k2x9v0nr1hcg   web.1         node-1    Running         Running 2 minutes ago
a8f3l2m4n5b6    \\_ web.1     node-1    Shutdown        Failed 3 minutes ago     \"task: non-zero exit (1)\"
p0o9i8u7y6t5    \\_ web.1     node-2    Shutdown        Shutdown 4 minutes ago
";
    let columns = output(old_tasks, &["name", "current state", "-w", "error~exit", "--csv", "--no-header"]);
    assert_eq!(columns, "\\_ web.1,Failed 3 minutes ago\n");
    let history = "\
IMAGE          CREATED       CREATED BY                            SIZE      COMMENT
3e23a5875458   8 days ago    /bin/sh -c #(nop) ENV LC_ALL=C.UTF-8  0B
8578938dd170   8 days ago    /bin/sh -c dpkg-reconfigure locales   1.245MB
";
    let columns = output(history, &["image", "created by", "-w", "size>1MB", "--csv", "--no-header"]);
    assert_eq!(columns, "8578938dd170,/bin/sh -c dpkg-reconfigure locales\n");
}

#[test]
fn a_date_in_a_single_row_is_under_the_whole_name() {
    let windows = "ID     START TIME            END TIME\ne5f6   2026-04-01 00:00:00   2026-04-07 12:30:00\n";
    assert_eq!(output(windows, &["end time"]), "2026-04-07 12:30:00\n");
}

#[test]
fn names_with_one_space_between_their_columns_are_apart() {
    let units = "\
UNIT           LOAD   ACTIVE SUB     DESCRIPTION
cron.service   loaded active running Regular background program processing daemon
dbus.service   loaded active running D-Bus System Message Bus
";
    assert_eq!(output(units, &["active", "sub", "--csv", "--no-header"]), "active,running\nactive,running\n");
    let full_disk = "\
Filesystem      Size  Used Avail Use% Mounted on
/dev/sda1       1.2T  1.1T 1023M 100% /
";
    assert_eq!(output(full_disk, &["used", "use%", "mounted on", "--csv", "--no-header"]), "1.1T,100%,/\n");
    let sessions = "\
USER       TTY      FROM             LOGIN@   IDLE   JCPU   PCPU WHAT
ana        pts/0    10.0.0.3         09:12    1.00s  0.05s  0.01s w
";
    assert_eq!(output(sessions, &["what", "-w", "user=ana"]), "w\n");
    let jobs = "\
JOB               STATE OWNER      AGE
nightly-backup-01 READY mary       3d
web               READY john       2h
";
    assert_eq!(output(jobs, &["state", "owner", "--csv", "--no-header"]), "READY,mary\nREADY,john\n");
}

#[test]
fn a_table_of_numbers_has_a_column_for_each_word() {
    let vmstat = "\
procs -----------memory---------- ---swap-- -----io---- -system-- ------cpu-----
 r  b 交换 空闲 缓冲 缓存   si   so    bi    bo   in   cs us sy id wa st
 1  0  43560 2136756 312876 4630140   29   58   326   433 1246 2379 31  4 65  0  0
";
    assert_eq!(output(vmstat, &["空闲", "cs", "us", "--csv"]), "空闲,cs,us\n2136756,2379,31\n");
}

#[test]
fn a_title_before_the_header_is_skipped() {
    assert_eq!(output(NETSTAT, &["foreign address", "-w", "state=established"]), "10.0.0.9:51234\n");
}

#[test]
fn what_a_command_says_before_its_table_is_skipped() {
    let table = "NETWORK         NAME  UI   SQL\n10.0.0.0/24           yes  yes\n";
    let read = "NETWORK,NAME,UI,SQL\n10.0.0.0/24,,yes,yes\n";
    assert_eq!(output(&format!("Retrieving cluster allowlist...\n{table}"), &["--csv"]), read);
    assert_eq!(output(&format!("Loading...\n{table}"), &["--csv"]), read);
    assert_eq!(output(&format!("Looking for networks...\nThese are yours:\n\n{table}"), &["--csv"]), read);
}

#[test]
fn the_header_can_have_four_lines_before_it() {
    let nodetool = "\
Datacenter: north
=================
Status=Up/Down
|/ State=Normal/Leaving/Joining/Moving
--  Address    Load       Owns (effective)  Rack
UN  10.0.0.15  83.57 KiB  74.0%             rack1
DN  10.0.0.16  84.74 KiB  67.1%             rack1
";
    let read = "Address,Load,Owns (effective)\n10.0.0.15,83.57 KiB,74.0%\n10.0.0.16,84.74 KiB,67.1%\n";
    assert_eq!(output(nodetool, &["2", "3", "4", "--csv"]), read);
}

#[test]
fn the_names_are_over_a_line_from_side_to_side() {
    let chronyc = "\
210 Number of sources = 2
MS Name/IP address         Stratum Poll Reach LastRx Last sample
===============================================================================
^* time.example.com              2   6   377    34   +126us[ +182us] +/-   21ms
^- ntp.example.org               3  10   377   412  -1048us[-1048us] +/-   29ms
";
    let read = "Name/IP address,LastRx\ntime.example.com,34\nntp.example.org,412\n";
    assert_eq!(output(chronyc, &["2", "6", "--csv"]), read);
}

#[test]
fn values_can_start_before_their_name() {
    let chronyc = "\
MS Name/IP address         Stratum Poll Reach LastRx Last sample
===============================================================================
^* time.example.com              2   6   377    34  -1126us[-1182us] +/-   21ms
^- ntp.example.org               3  10   377   412  -1048us[-1048us] +/-   29ms
^- ntp.example.net               2  10   377     9  +3483us[+3483us] +/-   18ms
";
    let read = "\
LastRx,Last sample
34,-1126us[-1182us] +/-   21ms
412,-1048us[-1048us] +/-   29ms
9,+3483us[+3483us] +/-   18ms
";
    assert_eq!(output(chronyc, &["lastrx", "last sample", "--csv"]), read);
}

#[test]
fn a_name_over_values_that_are_only_under_one_of_its_words_is_whole() {
    let sources = "\
Name/IP Address            NP  NR  Span  Frequency  Freq Skew  Offset  Std Dev
==============================================================================
time.example.com           25  15   32m     -0.007      0.142   -878us   106us
ntp.example.org            26  16   35m     -0.132      0.283  -1169us   256us
";
    let read = "Freq Skew,Offset\n0.142,-878us\n0.283,-1169us\n";
    assert_eq!(output(sources, &["freq skew", "offset", "--csv"]), read);
}

#[test]
fn a_file_of_ls_is_not_a_title() {
    let files =
        "-rw-r--r--  1 ana   120 notes.txt\n-rw-r--r--  1 ana   340 draft.txt\n-rw-r--r--  1 ana  1204 letter.txt\n";
    assert_eq!(output(files, &["5", "--no-header"]), "draft.txt\nletter.txt\n");
}

#[test]
fn a_row_with_more_words_than_the_header_is_not_the_header() {
    let policies = "\
POLICY         SOURCE   APPLIES TO  SUMMARY
deny-all       local    all         deny when no rule decides
local-policy   local    all         allow two and deny one
other-policy   kit      box         allow three
";
    let read = "POLICY,APPLIES TO\ndeny-all,all\nlocal-policy,all\nother-policy,box\n";
    assert_eq!(output(policies, &["1", "3", "--csv"]), read);
}

#[test]
fn a_title_ends_the_table_before_it() {
    let sockets = "Active domain sockets\nProto RefCnt Type       Path\nunix  2      DGRAM      /run/log1\n";
    let output = run(&format!("{NETSTAT}{sockets}"), &["proto", "-w", "proto!=x"]);
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "tcp\nudp\nunix\n");
}

#[test]
fn a_summary_before_the_table_is_not_its_header() {
    let top = "
top - 03:26:03 up 10 days,  1:02,  1 user,  load average: 0.10, 0.20, 0.30
Tasks:   5 total,   1 running,   4 sleeping,   0 stopped,   0 zombie
%Cpu(s):  0.0 us,  3.1 sy,  0.0 ni, 96.9 id,  0.0 wa,  0.0 hi,  0.0 si,  0.0 st
MiB Mem :   7934.7 total,   1000.2 free,   2000.4 used,   5000.1 buff/cache

    PID USER      PR  NI  %CPU  %MEM     TIME+ COMMAND
      1 root      20   0   0.0   0.0   0:00.02 init
     42 ana       20   0   6.2   0.1   0:00.10 top -b
";
    assert_eq!(output(top, &["1", "8", "--csv", "--no-header"]), "1,init\n42,top -b\n");
    let fdisk = "
Disk /dev/sda: 100 GiB, 107374182400 bytes, 209715200 sectors
Units: sectors of 1 * 512 = 512 bytes
Disklabel type: gpt

Device       Start       End   Sectors  Size Type
/dev/sda1     2048   1050623   1048576  512M EFI System
/dev/sda2  1050624 209713151 208662528 99.5G Linux filesystem
";
    assert_eq!(
        output(fdisk, &["1", "6", "--csv", "--no-header"]),
        "/dev/sda1,EFI System\n/dev/sda2,Linux filesystem\n"
    );
}

#[test]
fn a_header_that_starts_like_a_summary_is_read() {
    let iostat = "
Linux 6.10 (host)   12/27/26   (8 CPU)

avg-cpu:  %user   %nice %system %iowait  %steal   %idle
           0.35    0.00    0.36    0.01    0.00   99.28

Device             tps    kB_read/s
vda               3.05        15.36
";
    let (user, _) = output_with_warning(iostat, &["2", "7", "--csv", "--no-header"]);
    assert_eq!(user, "0.35,99.28\n");
}

#[test]
fn a_command_after_the_time_is_its_own_column() {
    let ps = "  PID       TIME COMMAND\n    1   15:23.64 /sbin/launchd\n   42    0:04.90 /usr/libexec/milod -x\n";
    assert_eq!(output(ps, &["command"]), "/sbin/launchd\n/usr/libexec/milod -x\n");
}

#[test]
fn a_few_sockets_have_their_values_apart() {
    // The values are one position to the left of their names.
    let lsof = "\
COMMAND  PID     USER FD   TYPE   DEVICE SIZE/OFF NODE NAME
python3 1197      ana 3u  IPv4 27534066      0t0  TCP *:8011 (LISTEN)
python3 1200      ana 3u  IPv6 27533108      0t0  TCP localhost:8012 (LISTEN)
";
    let sockets = output(lsof, &["type", "device", "node", "name", "--csv", "--no-header"]);
    assert_eq!(sockets, "IPv4,27534066,TCP,*:8011 (LISTEN)\nIPv6,27533108,TCP,localhost:8012 (LISTEN)\n");
}

#[test]
fn a_date_of_several_words_is_one_value() {
    let ps = "\
USER       PID                  STARTED CMD
root         1 Sun Dec 27 03:26:03 2026 /sbin/init splash
ana       1154 Sun Dec  6 13:27:20 2026 vim
";
    assert_eq!(
        output(ps, &["started", "cmd", "--csv", "--no-header"]),
        "Sun Dec 27 03:26:03 2026,/sbin/init splash\nSun Dec  6 13:27:20 2026,vim\n"
    );
}

#[test]
fn tables_with_borders_are_read() {
    assert_eq!(output(PSQL, &["name", "city", "--csv"]), "name,city\nAna Núñez,Vigo\nLeo,\n");
}

#[test]
fn the_names_are_over_the_line_and_not_in_a_title() {
    let functions = "\
                    List of functions
   Schema   |       Name       | Result data type | Type
------------+------------------+------------------+------
 pg_catalog | pg_column_size   | integer          | func
 pg_catalog | pg_indexes_size  | bigint           | func
";
    let read = "Schema,Name,Result data type,Type\n\
                pg_catalog,pg_column_size,integer,func\npg_catalog,pg_indexes_size,bigint,func\n";
    assert_eq!(output(functions, &["--csv"]), read);
    let users = "+----+------+\n| id | name |\n+----+------+\n|  7 | Ana  |\n+----+------+\n";
    assert_eq!(output(users, &["--csv"]), "id,name\n7,Ana\n");
    let instances = "\
----------------------------------
|        DescribeInstances       |
+----------+----------+----------+
|    Id    |   Name   |  State   |
+----------+----------+----------+
|  i-0a1   |  web     |  running |
|  i-0a2   |  db main |  stopped |
+----------+----------+----------+
";
    assert_eq!(output(instances, &["--csv"]), "Id,Name,State\ni-0a1,web,running\ni-0a2,db main,stopped\n");
}

#[test]
fn borders_can_be_dotted_or_double() {
    let dotted = "\
╭──────────────────────────╮
┊ Node   ┊ Port ┊ State    ┊
╞══════════════════════════╡
┊ north  ┊ 7001 ┊ UpToDate ┊
┊ south  ┊      ┊ Diskless ┊
╰──────────────────────────╯
";
    assert_eq!(output(dotted, &["--csv"]), "Node,Port,State\nnorth,7001,UpToDate\nsouth,,Diskless\n");
    let double = "╔══════╦══════╗\n║ Name ║ Size ║\n╠══════╬══════╣\n║ web  ║ 12M  ║\n╚══════╩══════╝\n";
    assert_eq!(output(double, &["--csv"]), "Name,Size\nweb,12M\n");
}

#[test]
fn a_name_can_go_on_in_the_line_below() {
    let endpoints = "\
ENDPOINT   POLICY (ingress)   POLICY (egress)   IDENTITY   STATUS
           ENFORCEMENT        ENFORCEMENT
232        Enabled            Disabled          16530      ready
726        Disabled           Disabled          1          ready
";
    let read = "ENDPOINT,POLICY (egress) ENFORCEMENT\n232,Disabled\n726,Disabled\n";
    assert_eq!(output(endpoints, &["endpoint", "policy (egress)", "--csv"]), read);
    let first_without_name = "NAME   STATE   OWNER\n       READY   ANA\nweb    READY   JOHN\n";
    assert_eq!(output(first_without_name, &["state", "owner", "--csv", "--no-header"]), "READY,ANA\nREADY,JOHN\n");
}

#[test]
fn a_name_of_two_words_tells_about_another_with_the_same_second_word() {
    let charts = "\
NAME         CHART VERSION APP VERSION DESCRIPTION
stable/web   1.3.2         v0.20.0     A web server
stable/db    0.4.1         v1.2.10     A database
";
    let read = "CHART VERSION,APP VERSION\n1.3.2,v0.20.0\n0.4.1,v1.2.10\n";
    assert_eq!(output(charts, &["chart version", "app version", "--csv"]), read);
}

#[test]
fn a_border_inside_a_value_does_not_lose_its_row() {
    let psql = " id | shell  | city\n----+--------+------\n  1 | a | b  | Vigo\n  2 | sort   |\n(2 rows)\n";
    assert_eq!(output(psql, &["shell", "city", "--csv"]), "shell,city\na | b,Vigo\nsort,\n");
    let mysql = "+----+-------+\n| id | shell |\n+----+-------+\n|  1 | a|b   |\n|  2 | sort  |\n+----+-------+\n";
    assert_eq!(output(mysql, &["shell", "-w", "id<3"]), "a|b\nsort\n");
}

#[test]
fn a_value_of_several_lines_is_not_several_rows() {
    let databases = "\
   Name    | Owner | Access privileges
-----------+-------+-------------------
 shop      | ana   |
 template0 | ana   | =c/ana           +
           |       | ana=CTc/ana
 c++       | leo   | leo=CTc/leo
(3 rows)
";
    let (values, warning) = output_with_warning(databases, &["name", "access", "--csv", "--no-header"]);
    assert_eq!(values, "shop,\ntemplate0,=c/ana\nc++,leo=CTc/leo\n");
    assert_eq!(warning, "bycol: a line that is not a row of the table was not read\n");
}

#[test]
fn a_row_with_its_borders_in_other_places_is_reported() {
    let (names, warning) = output_with_warning("| id | name |\n|----|------|\n| 1 | a | b |\n| 2 | c |\n", &["name"]);
    assert_eq!(names, "c\n");
    assert_eq!(warning, "bycol: a line that is not a row of the table was not read\n");
}

#[test]
fn an_underlined_header_is_read() {
    let pip_list = "Package    Version\n---------- -------\npip        25.3\nsetuptools 80.9.0\n";
    assert_eq!(output(pip_list, &["version", "-w", "package=pip"]), "25.3\n");
}

#[test]
fn dashes_only_under_the_names_are_not_a_row() {
    let processes = "
 NPM(K)    PM(M)      WS(M)     CPU(s)      Id  SI ProcessName
 ------    -----      -----     ------      --  -- -----------
      0     0.00       0.42       0.00       1   1 sleep
     12   104.10    1220.91       0.35   10044  44 pwsh
";
    assert_eq!(
        output(processes, &["id", "ws", "processname", "--csv"]),
        "Id,WS(M),ProcessName\n1,0.42,sleep\n10044,1220.91,pwsh\n"
    );
}

#[test]
fn a_header_over_dashes_can_have_two_lines() {
    let pings = "
   Destination: server

Ping Source           Address                   Latency BufferSize Status
                                                   (ms)        (B)
---- ------           -------                   ------- ---------- ------
   1 LAPTOP           10.0.0.44                      24         32 Success
   2 LAPTOP           *                               *          * TimedOut
";
    let columns = output(pings, &["latency", "buffersize", "status", "--csv"]);
    assert_eq!(columns, "Latency (ms),BufferSize (B),Status\n24,32,Success\n*,*,TimedOut\n");
    let services = "
Name    Status StartType DependentServi
                         ces
----    ------ --------- --------------
audio  Running Automatic {}
backup Stopped    Manual {network, sto…
";
    assert_eq!(
        output(services, &["name", "dependentservices", "--csv", "--no-header"]),
        "audio,{}\nbackup,\"{network, sto…\"\n"
    );
}

#[test]
fn names_as_long_as_their_dashes_are_not_reported() {
    let shares = "\
AddressPrefix ReceivedBytes SentBytes
------------- ------------- ---------
10.0.2.0/24        78173301         0
10.0.4.0/24               0       512
";
    assert_eq!(output(shares, &["sentbytes", "-w", "receivedbytes=0"]), "512\n");
    let pasted = "Name Status Start\n---- ------ -----\nbackup Stopped Manual\n";
    let (_, warning) = output_with_warning(pasted, &["name"]);
    assert_eq!(warning, "bycol: check line 3 of the input: it does not line up with the header\n");
}

#[test]
fn a_long_value_can_start_before_the_dashes() {
    let files = "\
Mode                 LastWriteTime         Length Name
----                 -------------         ------ ----
d-----         3/12/2026   9:01 AM                My Documents
-a----         3/12/2026  10:22 PM       12345678 report final.docx
";
    let read = "\
Mode,LastWriteTime,Length,Name
d-----,3/12/2026   9:01 AM,,My Documents
-a----,3/12/2026  10:22 PM,12345678,report final.docx
";
    assert_eq!(output(files, &["--csv"]), read);
}

#[test]
fn the_header_of_dpkg_is_under_its_legend() {
    let packages = "\
Desired=Unknown/Install/Remove/Purge/Hold
| Status=Not/Inst/Conf-files/Unpacked/halF-conf/Half-inst/trig-aWait/Trig-pend
|/ Err?=(none)/Reinst-required (Status,Err: uppercase=bad)
||/ Name           Version      Architecture Description
+++-==============-============-============-=================================
ii  apt            3.0.3        arm64        commandline package manager
rc  bash           5.2.37-2     arm64        GNU Bourne Again SHell
";
    assert_eq!(output(packages, &["name", "version", "-w", "1=rc", "--csv"]), "Name,Version\nbash,5.2.37-2\n");
    assert_eq!(output(packages, &["4", "5"]).lines().last(), Some("arm64         GNU Bourne Again SHell"));
}

#[test]
fn the_mark_and_the_legend_of_systemctl_are_not_values() {
    let units = "
  UNIT                      LOAD   ACTIVE SUB     DESCRIPTION
  cron.service              loaded active running Regular background program processing daemon
● backup.service            loaded failed failed  Nightly backup
  ssh.service               loaded active running OpenBSD Secure Shell server

LOAD   = Reflects whether the unit definition was properly loaded.
ACTIVE = The high-level unit activation state, i.e. generalization of SUB.
SUB    = The low-level unit activation state, values depend on unit type.
3 loaded units listed.
";
    let not_read = "bycol: 4 lines that are not rows of the table were not read\n".to_string();
    let failed = output_with_warning(units, &["unit", "-w", "active=failed"]);
    assert_eq!(failed, ("backup.service\n".to_string(), not_read.clone()));
    let newer = units.replace("\nLOAD  ", "\nLegend: LOAD  ").replace("\nSUB ", "\n        SUB ");
    let newer = newer.replace("\nACTIVE", "\n        ACTIVE").replace(" = ", " → ");
    let failed = output_with_warning(&newer, &["unit", "-w", "active=failed"]);
    assert_eq!(failed, ("backup.service\n".to_string(), not_read));
}

#[test]
fn links_and_style_codes_are_not_text() {
    let services = "\
\u{1b}[1mNAME   STATE\u{1b}(B\u{1b}[m
\u{1b}]8;;https://example.org/web\u{1b}\\web\u{1b}]8;;\u{1b}\\    up
\u{1b}]8;;https://example.org/db\u{7}db\u{1b}]8;;\u{7}     down
";
    assert_eq!(output(services, &["name", "state", "--csv"]), "NAME,STATE\nweb,up\ndb,down\n");
}

#[test]
fn tabs_between_columns_are_read() {
    assert_eq!(
        output("id\tfull name\tcity\n1\tAna\t\n2\tLeo Paz\tVigo\n", &["full", "city", "--csv"]),
        "full name,city\nAna,\nLeo Paz,Vigo\n"
    );
}

#[test]
fn each_table_that_has_the_columns_is_read() {
    let table = output(KUBECTL_GET_ALL, &["name"]);
    assert_eq!(table, "pod/api-0\nservice/api\n");
}

#[test]
fn tables_with_the_same_header_have_the_same_columns() {
    let samples = "SIZE USED\n  10    2\n\nSIZE USED\n1000000 8\n";
    assert_eq!(output(samples, &["--csv"]), "SIZE,USED\n10,2\n1000000,8\n");
}

#[test]
fn a_number_longer_than_the_ones_before_is_not_cut() {
    let mut processes = String::from("USER   SIZE NAME\n");
    for size in 10..6000 {
        processes.push_str(&format!("root {size:>6} job {size}\n"));
    }
    processes.push_str("root 123456 job\n");
    assert_eq!(output(&processes, &["size", "-w", "name=job"]), "123456\n");
}

#[test]
fn a_name_alone_in_its_line_belongs_to_the_next_one() {
    let df = "\
Filesystem           1K-blocks      Used Available Use% Mounted on
/dev/mapper/VolGroup00-LogVol00
                      10321208   4040204   5756716  42% /
tmpfs                   515444         0    515444   0% /dev/shm
";
    assert_eq!(
        output(df, &["filesystem", "used", "mounted", "--csv", "--no-header"]),
        "/dev/mapper/VolGroup00-LogVol00,4040204,/\ntmpfs,0,/dev/shm\n"
    );
}

#[test]
fn details_under_a_row_are_not_rows() {
    let ss = "\
State  Recv-Q  Send-Q  Local Address:Port   Peer Address:Port
ESTAB  0       36      10.0.0.5:22          10.0.0.9:51234
\t cubic wscale:7,7 rto:204 rtt:3.1/1.2
ESTAB  0       0       10.0.0.5:443         10.0.0.7:40112
\t cubic wscale:7,7 rto:208 rtt:7.4/2.9
";
    let (ports, warning) = output_with_warning(ss, &["local address"]);
    assert_eq!(ports, "10.0.0.5:22\n10.0.0.5:443\n");
    assert_eq!(warning, "bycol: 2 lines that are not rows of the table were not read\n");
}

#[test]
fn the_last_names_of_ss_are_two_without_a_space_between_them() {
    let ss = "\
State  Recv-Q Send-Q Local Address:Port  Peer Address:PortProcess
LISTEN 0      4096   127.0.0.53%lo:53         0.0.0.0:*
LISTEN 20     512        127.0.0.1:18080      0.0.0.0:*    users:((\"load\",pid=2800,fd=156))
";
    let found = output(ss, &["local", "peer", "process", "--csv"]);
    let expected = "\
Local Address:Port,Peer Address:Port,Process
127.0.0.53%lo:53,0.0.0.0:*,
127.0.0.1:18080,0.0.0.0:*,\"users:((\"\"load\"\",pid=2800,fd=156))\"
";
    assert_eq!(found, expected);
}

#[test]
fn the_queue_and_the_address_of_ss_are_not_one_column() {
    let ss = "\
State  Recv-Q Send-Q Local Address:Port  Peer Address:Port
UNCONN 0      0            0.0.0.0:5076       0.0.0.0:*
UNCONN 0      0                  *:5076             *:*
CLOSED sockets are not here
";
    let (found, _) = output_with_warning(ss, &["send-q", "local address:port", "--csv"]);
    assert!(found.starts_with("Send-Q,Local Address:Port\n0,0.0.0.0:5076\n0,*:5076\n"), "{found}");
}

#[test]
fn a_byte_order_mark_is_not_part_of_the_first_name() {
    let saved_by_powershell = "\u{feff}NAME     STATE\r\nUbuntu   Running\r\n";
    assert_eq!(output(saved_by_powershell, &["name", "state", "--csv"]), "NAME,STATE\nUbuntu,Running\n");
}

#[test]
fn rows_out_of_place_are_read_by_their_words_and_have_a_warning() {
    let route = "\
Destination     Gateway         Genmask         Flags Metric Ref    Use Iface
0.0.*.*         10.64.*.*       0.0.*.*         UG    0      0        0 pppoe-wan
10.64.*.*       0.0.*.*         255.255.*.* UH    0      0        0 pppoe-wan
192.168.*.*     0.0.*.*         255.255.*.*   U     0      0        0 br-lan
";
    let (found, warning) = output_with_warning(route, &["genmask", "flags", "use", "iface", "--csv"]);
    let expected = "\
Genmask,Flags,Use,Iface
0.0.*.*,UG,0,pppoe-wan
255.255.*.*,UH,0,pppoe-wan
255.255.*.*,U,0,br-lan
";
    assert_eq!(found, expected);
    assert_eq!(warning, "bycol: check line 3, 4 of the input: it does not line up with the header\n");
}

#[test]
fn the_type_and_the_name_of_ceph_are_one_column() {
    let osd_tree = "\
ID  CLASS  WEIGHT   TYPE NAME       STATUS  REWEIGHT  PRI-AFF
-1         3.05255  root default
-3         3.05255      host qa200
 0    ssd  0.21790          osd.0       up   1.00000  1.00000
 1    ssd  0.21790          osd.1       up   1.00000  1.00000
";
    let expected = "\
WEIGHT,TYPE NAME,REWEIGHT
3.05255,root default,
3.05255,host qa200,
0.21790,osd.0,1.00000
0.21790,osd.1,1.00000
";
    assert_eq!(output(osd_tree, &["weight", "type name", "reweight", "--csv"]), expected);
}

#[test]
fn the_names_can_be_in_the_second_line_of_the_header() {
    let iostat = "\
              disk0       cpu    load average
    KB/t  tps  MB/s  us sy id   1m   5m   15m
   20.10  100  1.96   5  3 92  1.71 1.92 2.02
    4.00   12  0.05   2  2 96  1.70 1.91 2.01
";
    assert_eq!(output(iostat, &["mb/s", "15m", "--csv"]), "MB/s,15m\n1.96,2.02\n0.05,2.01\n");
    assert_eq!(output(iostat, &["3", "9", "--csv"]), "MB/s,15m\n1.96,2.02\n0.05,2.01\n");
}

#[test]
fn a_single_row_with_a_long_number_has_all_its_columns() {
    let ps = "\
USER         PID %CPU %MEM    VSZ   RSS TTY      STAT START   TIME COMMAND
ana        81445 12.1 41.5 45816200 13291456 ?   Sl   21:52  10:26 /opt/render --all
";
    assert_eq!(output(ps, &["rss", "tty", "command", "--csv", "--no-header"]), "13291456,?,/opt/render --all\n");
    let pushed = "\
USER         PID %CPU %MEM    VSZ   RSS TTY      STAT START   TIME COMMAND
ana      2403955  100  8.6 58213672 21451488 pts/10 R 18:42   0:15 demangle -v
";
    let (values, _) = output_with_warning(pushed, &["tty", "stat", "start", "--csv", "--no-header"]);
    assert_eq!(values, "pts/10,R,18:42\n");
}

#[test]
fn a_table_that_lost_its_spaces_is_read_by_words() {
    let df = "\
Filesystem Size Used Avail Use% Mounted on
/dev/root 29G 6.6G 22G 24% /
tmpfs 1.0M 0 1.0M 0% /dev/shm
";
    let (values, warning) = output_with_warning(df, &["avail", "mounted on", "--csv", "--no-header"]);
    assert_eq!(values, "22G,/\n1.0M,/dev/shm\n");
    assert_eq!(warning, "bycol: check line 2, 3 of the input: it does not line up with the header\n");
    let docker = "CONTAINER ID IMAGE STATUS\n5f2c1d0a9b8e postgres:17 Up 3 days\n";
    let (_, warning) = output_with_warning(docker, &["image"]);
    assert_eq!(warning, "bycol: check line 2 of the input: it does not line up with the header\n");
}

#[test]
fn two_values_with_a_gap_between_them_are_not_one() {
    let docker = "\
CONTAINER ID   IMAGE        CREATED          STATUS                    PORTS      NAMES
1a3f426fd759   logstash:7   16 minutes ago   Created                              logstash
2943b4580697   elastic:7    17 minutes ago    Up 16 minutes (healthy)   9200/tcp   elastic
bc8cc80984c0   viewer:2     17 minutes ago   Up 16 minutes             8005/tcp   viewer
";
    let (status, _) = output_with_warning(docker, &["status", "ports", "--csv", "--no-header"]);
    assert_eq!(status, "Created,\nUp 16 minutes (healthy),9200/tcp\nUp 16 minutes,8005/tcp\n");
    let df = "\
Filesystem                     Size  Used Avail Use% Mounted on
/dev/root            47G     45G  2.9G  95% /
/dev/sda1            47G     45G  2.9G  95% /srv/my data
";
    let (_, warning) = output_with_warning(df, &["size"]);
    assert!(warning.contains("check line 2, 3"), "{warning}");
}

#[test]
fn a_command_can_count_bytes_instead_of_characters() {
    let lsof = "\
COMMAND  PID                 USER   FD   TYPE  DEVICE SIZE/OFF NODE NAME
python3 3073             jane doe    3u  IPv4 2797981      0t0  TCP *:5301 (LISTEN)
python3 3074      алексей2    3u  IPv4 2794994      0t0  TCP *:5302 (LISTEN)
python3 3076         山田太郎    3u  IPv4 2799651      0t0  TCP *:5304 (LISTEN)
";
    assert_eq!(output(lsof, &["user", "fd", "--csv", "--no-header"]), "jane doe,3u\nалексей2,3u\n山田太郎,3u\n");
}

const LS: &str = "\
total 24
-rw-r--r--  1 ana  staff     120 Dec 26 22:31 notes.txt
-rw-r--r--  1 ana  staff    4096 Dec  2 09:10 my very long name.pdf
drwxr-xr-x  3 ana  staff      96 Nov 30  2025 a folder
-rw-r--r--  1 root staff 1048576 Dec 26 22:31 disk.img
-rw-r--r--  1 ana  staff       0 Dec 26 22:31 empty
";

#[test]
fn a_table_without_a_header_has_numbers() {
    assert_eq!(output(LS, &["--headless", "9", "-w", "5>1000"]), "my very long name.pdf\ndisk.img\n");
    assert_eq!(output(LS, &["--headless", "3", "5", "--tsv"]).lines().next(), Some("ana\t120"));
    assert!(failure(LS, &["--headless", "size"]).contains("The columns are: 1, 2, 3"));
}

#[test]
fn few_rows_without_a_header_are_reported() {
    let (names, warning) = output_with_warning("1 my file\n2 an exam\n", &["--headless", "2"]);
    assert_eq!(names, "my\nan\n");
    assert_eq!(warning, "bycol: with fewer than 5 rows the columns can be wrong. See them with --list\n");
}

#[test]
fn a_command_that_does_not_end_shows_its_rows() {
    /// Only reached if the rows are not shown.
    const TIMEOUT: Duration = Duration::from_secs(60);
    let mut child = Command::new(env!("CARGO_BIN_EXE_bycol"))
        .arg("mounted")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(DF.as_bytes()).unwrap();
    let (sender, lines) = mpsc::channel();
    let output = BufReader::new(child.stdout.take().unwrap());
    thread::spawn(move || output.lines().try_for_each(|line| sender.send(line.unwrap())));

    assert_eq!(lines.recv_timeout(TIMEOUT).as_deref(), Ok("/"));
    input.write_all(b"tmpfs            64M     0   64M   0% /run\n").unwrap();
    drop(input);
    let rest: Vec<String> = lines.iter().collect();
    assert_eq!(rest, ["/dev", "/mnt/my disk", "/run"]);
    assert!(child.wait().unwrap().success());
}

#[test]
fn windows_line_ends_and_colours_are_ignored() {
    assert_eq!(output("NAME   STATE\r\n\u{1b}[32mweb\u{1b}[0m    up\r\n", &["state"]), "up\n");
}

#[test]
fn json_has_the_names_of_the_header() {
    let json = output(DOCKER_PS, &["container-id", "status", "--json", "-w", "names=shop-db"]);
    assert_eq!(json, "[\n  {\"CONTAINER ID\": \"5f2c1d0a9b8e\", \"STATUS\": \"Up 3 days\"}\n]\n");
}

#[test]
fn a_wrong_name_shows_the_columns() {
    let error = failure(DF, &["free"]);
    assert_eq!(
        error,
        "bycol: there is no column 'free'. The columns are: Filesystem, Size, Used, Avail, Use%, Mounted on\n"
    );
}

#[test]
fn a_comparison_without_sense_is_an_error() {
    assert!(failure(KUBECTL_PODS, &["name", "-w", "status>3"]).contains("no value of STATUS can be compared"));
}

#[test]
fn no_input_gives_no_rows() {
    assert_eq!(output("", &["name"]), "");
    assert_eq!(output("", &["--json"]), "[]\n");
}

#[test]
fn a_row_that_does_not_line_up_is_reported() {
    let output =
        run("NAME   STATE   PORT\nweb    up      80\ndb     down    5432\n2 of 14 services shown\n", &["state"]);
    assert!(output.status.success());
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(errors.starts_with("bycol: check line 4 of the input"), "{errors}");
}
