//! `java.util.TimSort` as JDK 8 ships it, for `List.sort(comparator)`.
//!
//! While a mod is dragged, `HudLayoutEditorGui.drawScreen` sorts its mod
//! list every frame with a comparator that breaks the `Comparator`
//! contract (it answers 1 both ways for equal distances, and 0 for the
//! dragged mod). The order Java leaves the list in, and whether it gives
//! up half way with "Comparison method violates its general contract!"
//! (caught and printed by the editor), depend on this exact algorithm, so
//! it is ported line by line from OpenJDK 8u's `TimSort.java` (Corretto
//! 8u502), with its `int` indices. The `assert`s are left out, as the JVM
//! runs without `-ea`.

const MIN_MERGE: i32 = 32;
const MIN_GALLOP: i32 = 7;

/// Why TimSort gave up. The slice is still a permutation of its input,
/// partly sorted, as Java leaves the array.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortError {
    /// `IllegalArgumentException("Comparison method violates its general
    /// contract!")` from `mergeLo` / `mergeHi`.
    Contract,
    /// `ArrayIndexOutOfBoundsException` from `pushRun` on a full run stack.
    RunStack,
}

impl std::fmt::Display for SortError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SortError::Contract => f.write_str("Comparison method violates its general contract!"),
            SortError::RunStack => f.write_str("TimSort run stack overflow"),
        }
    }
}

/// `Arrays.sort(a, 0, a.length, c)` (what `ArrayList.sort(c)` calls): `c`
/// answers like `Comparator.compare`, negative when its first argument
/// goes first.
pub fn sort<T: Copy>(a: &mut [T], mut c: impl FnMut(&T, &T) -> i32) -> Result<(), SortError> {
    let c = &mut c;
    let mut lo: i32 = 0;
    let hi = a.len() as i32;
    let mut n_remaining = hi - lo;
    if n_remaining < 2 {
        return Ok(());
    }
    if n_remaining < MIN_MERGE {
        let init_run_len = count_run_and_make_ascending(a, lo, hi, c);
        binary_sort(a, lo, hi, lo + init_run_len, c);
        return Ok(());
    }
    let mut ts = TimSort::new(a.len() as i32);
    let min_run = min_run_length(n_remaining);
    loop {
        let mut run_len = count_run_and_make_ascending(a, lo, hi, c);
        if run_len < min_run {
            let force = if n_remaining <= min_run {
                n_remaining
            } else {
                min_run
            };
            binary_sort(a, lo, lo + force, lo + run_len, c);
            run_len = force;
        }
        ts.push_run(lo, run_len)?;
        ts.merge_collapse(a, c)?;
        lo += run_len;
        n_remaining -= run_len;
        if n_remaining == 0 {
            break;
        }
    }
    ts.merge_force_collapse(a, c)
}

/// `a[i]` for a Java `int` index.
fn at<T: Copy>(a: &[T], i: i32) -> T {
    a[i as usize]
}

fn binary_sort<T: Copy, C: FnMut(&T, &T) -> i32>(
    a: &mut [T],
    lo: i32,
    hi: i32,
    mut start: i32,
    c: &mut C,
) {
    if start == lo {
        start += 1;
    }
    while start < hi {
        let pivot = at(a, start);
        let mut left = lo;
        let mut right = start;
        while left < right {
            let mid = ((left + right) as u32 >> 1) as i32;
            if c(&pivot, &a[mid as usize]) < 0 {
                right = mid;
            } else {
                left = mid + 1;
            }
        }
        // The switch on `start - left` and the arraycopy all move
        // [left, start) up by one.
        a.copy_within(left as usize..start as usize, left as usize + 1);
        a[left as usize] = pivot;
        start += 1;
    }
}

fn count_run_and_make_ascending<T: Copy, C: FnMut(&T, &T) -> i32>(
    a: &mut [T],
    lo: i32,
    hi: i32,
    c: &mut C,
) -> i32 {
    let mut run_hi = lo + 1;
    if run_hi == hi {
        return 1;
    }
    let descending = c(&a[run_hi as usize], &a[lo as usize]) < 0;
    run_hi += 1;
    if descending {
        while run_hi < hi && c(&a[run_hi as usize], &a[(run_hi - 1) as usize]) < 0 {
            run_hi += 1;
        }
        reverse_range(a, lo, run_hi);
    } else {
        while run_hi < hi && c(&a[run_hi as usize], &a[(run_hi - 1) as usize]) >= 0 {
            run_hi += 1;
        }
    }
    run_hi - lo
}

fn reverse_range<T>(a: &mut [T], lo: i32, hi: i32) {
    a[lo as usize..hi as usize].reverse();
}

fn min_run_length(mut n: i32) -> i32 {
    let mut r = 0;
    while n >= MIN_MERGE {
        r |= n & 1;
        n >>= 1;
    }
    n + r
}

fn gallop_left<T: Copy, C: FnMut(&T, &T) -> i32>(
    key: T,
    a: &[T],
    base: i32,
    len: i32,
    hint: i32,
    c: &mut C,
) -> i32 {
    let mut last_ofs: i32 = 0;
    let mut ofs: i32 = 1;
    if c(&key, &a[(base + hint) as usize]) > 0 {
        let max_ofs = len - hint;
        while ofs < max_ofs && c(&key, &a[(base + hint + ofs) as usize]) > 0 {
            last_ofs = ofs;
            ofs = ofs.wrapping_shl(1).wrapping_add(1);
            if ofs <= 0 {
                ofs = max_ofs;
            }
        }
        if ofs > max_ofs {
            ofs = max_ofs;
        }
        last_ofs += hint;
        ofs += hint;
    } else {
        let max_ofs = hint + 1;
        while ofs < max_ofs && c(&key, &a[(base + hint - ofs) as usize]) <= 0 {
            last_ofs = ofs;
            ofs = ofs.wrapping_shl(1).wrapping_add(1);
            if ofs <= 0 {
                ofs = max_ofs;
            }
        }
        if ofs > max_ofs {
            ofs = max_ofs;
        }
        let tmp = last_ofs;
        last_ofs = hint - ofs;
        ofs = hint - tmp;
    }
    last_ofs += 1;
    while last_ofs < ofs {
        let m = last_ofs + (((ofs - last_ofs) as u32) >> 1) as i32;
        if c(&key, &a[(base + m) as usize]) > 0 {
            last_ofs = m + 1;
        } else {
            ofs = m;
        }
    }
    ofs
}

fn gallop_right<T: Copy, C: FnMut(&T, &T) -> i32>(
    key: T,
    a: &[T],
    base: i32,
    len: i32,
    hint: i32,
    c: &mut C,
) -> i32 {
    let mut ofs: i32 = 1;
    let mut last_ofs: i32 = 0;
    if c(&key, &a[(base + hint) as usize]) < 0 {
        let max_ofs = hint + 1;
        while ofs < max_ofs && c(&key, &a[(base + hint - ofs) as usize]) < 0 {
            last_ofs = ofs;
            ofs = ofs.wrapping_shl(1).wrapping_add(1);
            if ofs <= 0 {
                ofs = max_ofs;
            }
        }
        if ofs > max_ofs {
            ofs = max_ofs;
        }
        let tmp = last_ofs;
        last_ofs = hint - ofs;
        ofs = hint - tmp;
    } else {
        let max_ofs = len - hint;
        while ofs < max_ofs && c(&key, &a[(base + hint + ofs) as usize]) >= 0 {
            last_ofs = ofs;
            ofs = ofs.wrapping_shl(1).wrapping_add(1);
            if ofs <= 0 {
                ofs = max_ofs;
            }
        }
        if ofs > max_ofs {
            ofs = max_ofs;
        }
        last_ofs += hint;
        ofs += hint;
    }
    last_ofs += 1;
    while last_ofs < ofs {
        let m = last_ofs + (((ofs - last_ofs) as u32) >> 1) as i32;
        if c(&key, &a[(base + m) as usize]) < 0 {
            ofs = m;
        } else {
            last_ofs = m + 1;
        }
    }
    ofs
}

/// `System.arraycopy` within one array.
fn copy_within<T: Copy>(a: &mut [T], src: i32, dest: i32, len: i32) {
    a.copy_within(src as usize..(src + len) as usize, dest as usize);
}

/// `System.arraycopy` from the temporary array.
fn copy_from<T: Copy>(a: &mut [T], dest: i32, tmp: &[T], src: i32, len: i32) {
    a[dest as usize..(dest + len) as usize]
        .copy_from_slice(&tmp[src as usize..(src + len) as usize]);
}

/// A `TimSort` instance: the pending runs and `minGallop`.
struct TimSort {
    min_gallop: i32,
    stack_size: i32,
    run_base: Vec<i32>,
    run_len: Vec<i32>,
}

impl TimSort {
    fn new(len: i32) -> Self {
        let stack_len = if len < 120 {
            5
        } else if len < 1542 {
            10
        } else if len < 119151 {
            24
        } else {
            49
        };
        TimSort {
            min_gallop: MIN_GALLOP,
            stack_size: 0,
            run_base: vec![0; stack_len],
            run_len: vec![0; stack_len],
        }
    }

    fn push_run(&mut self, run_base: i32, run_len: i32) -> Result<(), SortError> {
        let i = self.stack_size as usize;
        if i >= self.run_base.len() {
            return Err(SortError::RunStack);
        }
        self.run_base[i] = run_base;
        self.run_len[i] = run_len;
        self.stack_size += 1;
        Ok(())
    }

    fn len_at(&self, i: i32) -> i32 {
        self.run_len[i as usize]
    }

    fn merge_collapse<T: Copy, C: FnMut(&T, &T) -> i32>(
        &mut self,
        a: &mut [T],
        c: &mut C,
    ) -> Result<(), SortError> {
        while self.stack_size > 1 {
            let mut n = self.stack_size - 2;
            if n > 0 && self.len_at(n - 1) <= self.len_at(n) + self.len_at(n + 1) {
                if self.len_at(n - 1) < self.len_at(n + 1) {
                    n -= 1;
                }
                self.merge_at(n, a, c)?;
            } else if self.len_at(n) <= self.len_at(n + 1) {
                self.merge_at(n, a, c)?;
            } else {
                break;
            }
        }
        Ok(())
    }

    fn merge_force_collapse<T: Copy, C: FnMut(&T, &T) -> i32>(
        &mut self,
        a: &mut [T],
        c: &mut C,
    ) -> Result<(), SortError> {
        while self.stack_size > 1 {
            let mut n = self.stack_size - 2;
            if n > 0 && self.len_at(n - 1) < self.len_at(n + 1) {
                n -= 1;
            }
            self.merge_at(n, a, c)?;
        }
        Ok(())
    }

    fn merge_at<T: Copy, C: FnMut(&T, &T) -> i32>(
        &mut self,
        i: i32,
        a: &mut [T],
        c: &mut C,
    ) -> Result<(), SortError> {
        let iu = i as usize;
        let mut base1 = self.run_base[iu];
        let mut len1 = self.run_len[iu];
        let base2 = self.run_base[iu + 1];
        let mut len2 = self.run_len[iu + 1];
        self.run_len[iu] = len1 + len2;
        if i == self.stack_size - 3 {
            self.run_base[iu + 1] = self.run_base[iu + 2];
            self.run_len[iu + 1] = self.run_len[iu + 2];
        }
        self.stack_size -= 1;
        let k = gallop_right(at(a, base2), a, base1, len1, 0, c);
        base1 += k;
        len1 -= k;
        if len1 == 0 {
            return Ok(());
        }
        len2 = gallop_left(at(a, base1 + len1 - 1), a, base2, len2, len2 - 1, c);
        if len2 == 0 {
            return Ok(());
        }
        if len1 <= len2 {
            self.merge_lo(a, base1, len1, base2, len2, c)
        } else {
            self.merge_hi(a, base1, len1, base2, len2, c)
        }
    }

    fn merge_lo<T: Copy, C: FnMut(&T, &T) -> i32>(
        &mut self,
        a: &mut [T],
        base1: i32,
        mut len1: i32,
        base2: i32,
        mut len2: i32,
        c: &mut C,
    ) -> Result<(), SortError> {
        let tmp: Vec<T> = a[base1 as usize..(base1 + len1) as usize].to_vec();
        let mut cursor1: i32 = 0;
        let mut cursor2 = base2;
        let mut dest = base1;
        a[dest as usize] = at(a, cursor2);
        dest += 1;
        cursor2 += 1;
        len2 -= 1;
        if len2 == 0 {
            copy_from(a, dest, &tmp, cursor1, len1);
            return Ok(());
        }
        if len1 == 1 {
            copy_within(a, cursor2, dest, len2);
            a[(dest + len2) as usize] = tmp[cursor1 as usize];
            return Ok(());
        }
        let mut min_gallop = self.min_gallop;
        'outer: loop {
            let mut count1: i32 = 0;
            let mut count2: i32 = 0;
            loop {
                if c(&a[cursor2 as usize], &tmp[cursor1 as usize]) < 0 {
                    a[dest as usize] = at(a, cursor2);
                    dest += 1;
                    cursor2 += 1;
                    count2 += 1;
                    count1 = 0;
                    len2 -= 1;
                    if len2 == 0 {
                        break 'outer;
                    }
                } else {
                    a[dest as usize] = tmp[cursor1 as usize];
                    dest += 1;
                    cursor1 += 1;
                    count1 += 1;
                    count2 = 0;
                    len1 -= 1;
                    if len1 == 1 {
                        break 'outer;
                    }
                }
                if (count1 | count2) >= min_gallop {
                    break;
                }
            }
            loop {
                count1 = gallop_right(at(a, cursor2), &tmp, cursor1, len1, 0, c);
                if count1 != 0 {
                    copy_from(a, dest, &tmp, cursor1, count1);
                    dest += count1;
                    cursor1 += count1;
                    len1 -= count1;
                    if len1 <= 1 {
                        break 'outer;
                    }
                }
                a[dest as usize] = at(a, cursor2);
                dest += 1;
                cursor2 += 1;
                len2 -= 1;
                if len2 == 0 {
                    break 'outer;
                }
                count2 = gallop_left(tmp[cursor1 as usize], a, cursor2, len2, 0, c);
                if count2 != 0 {
                    copy_within(a, cursor2, dest, count2);
                    dest += count2;
                    cursor2 += count2;
                    len2 -= count2;
                    if len2 == 0 {
                        break 'outer;
                    }
                }
                a[dest as usize] = tmp[cursor1 as usize];
                dest += 1;
                cursor1 += 1;
                len1 -= 1;
                if len1 == 1 {
                    break 'outer;
                }
                min_gallop -= 1;
                if !(count1 >= MIN_GALLOP || count2 >= MIN_GALLOP) {
                    break;
                }
            }
            if min_gallop < 0 {
                min_gallop = 0;
            }
            min_gallop += 2;
        }
        self.min_gallop = min_gallop.max(1);
        if len1 == 1 {
            copy_within(a, cursor2, dest, len2);
            a[(dest + len2) as usize] = tmp[cursor1 as usize];
            Ok(())
        } else if len1 == 0 {
            Err(SortError::Contract)
        } else {
            copy_from(a, dest, &tmp, cursor1, len1);
            Ok(())
        }
    }

    fn merge_hi<T: Copy, C: FnMut(&T, &T) -> i32>(
        &mut self,
        a: &mut [T],
        base1: i32,
        mut len1: i32,
        base2: i32,
        mut len2: i32,
        c: &mut C,
    ) -> Result<(), SortError> {
        let tmp: Vec<T> = a[base2 as usize..(base2 + len2) as usize].to_vec();
        let tmp_base: i32 = 0;
        let mut cursor1 = base1 + len1 - 1;
        let mut cursor2 = tmp_base + len2 - 1;
        let mut dest = base2 + len2 - 1;
        a[dest as usize] = at(a, cursor1);
        dest -= 1;
        cursor1 -= 1;
        len1 -= 1;
        if len1 == 0 {
            copy_from(a, dest - (len2 - 1), &tmp, tmp_base, len2);
            return Ok(());
        }
        if len2 == 1 {
            dest -= len1;
            cursor1 -= len1;
            copy_within(a, cursor1 + 1, dest + 1, len1);
            a[dest as usize] = tmp[cursor2 as usize];
            return Ok(());
        }
        let mut min_gallop = self.min_gallop;
        'outer: loop {
            let mut count1: i32 = 0;
            let mut count2: i32 = 0;
            loop {
                if c(&tmp[cursor2 as usize], &a[cursor1 as usize]) < 0 {
                    a[dest as usize] = at(a, cursor1);
                    dest -= 1;
                    cursor1 -= 1;
                    count1 += 1;
                    count2 = 0;
                    len1 -= 1;
                    if len1 == 0 {
                        break 'outer;
                    }
                } else {
                    a[dest as usize] = tmp[cursor2 as usize];
                    dest -= 1;
                    cursor2 -= 1;
                    count2 += 1;
                    count1 = 0;
                    len2 -= 1;
                    if len2 == 1 {
                        break 'outer;
                    }
                }
                if (count1 | count2) >= min_gallop {
                    break;
                }
            }
            loop {
                count1 = len1 - gallop_right(tmp[cursor2 as usize], a, base1, len1, len1 - 1, c);
                if count1 != 0 {
                    dest -= count1;
                    cursor1 -= count1;
                    len1 -= count1;
                    copy_within(a, cursor1 + 1, dest + 1, count1);
                    if len1 == 0 {
                        break 'outer;
                    }
                }
                a[dest as usize] = tmp[cursor2 as usize];
                dest -= 1;
                cursor2 -= 1;
                len2 -= 1;
                if len2 == 1 {
                    break 'outer;
                }
                count2 = len2 - gallop_left(at(a, cursor1), &tmp, tmp_base, len2, len2 - 1, c);
                if count2 != 0 {
                    dest -= count2;
                    cursor2 -= count2;
                    len2 -= count2;
                    copy_from(a, dest + 1, &tmp, cursor2 + 1, count2);
                    if len2 <= 1 {
                        break 'outer;
                    }
                }
                a[dest as usize] = at(a, cursor1);
                dest -= 1;
                cursor1 -= 1;
                len1 -= 1;
                if len1 == 0 {
                    break 'outer;
                }
                min_gallop -= 1;
                if !(count1 >= MIN_GALLOP || count2 >= MIN_GALLOP) {
                    break;
                }
            }
            if min_gallop < 0 {
                min_gallop = 0;
            }
            min_gallop += 2;
        }
        self.min_gallop = min_gallop.max(1);
        if len2 == 1 {
            dest -= len1;
            cursor1 -= len1;
            copy_within(a, cursor1 + 1, dest + 1, len1);
            a[dest as usize] = tmp[cursor2 as usize];
            Ok(())
        } else if len2 == 0 {
            Err(SortError::Contract)
        } else {
            copy_from(a, dest - (len2 - 1), &tmp, tmp_base, len2);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Vec<i32> {
        s.split(',').map(|v| v.parse().unwrap()).collect()
    }

    /// The editor's comparator shape: never 0 except for the dragged mod,
    /// and 1 both ways for equal keys.
    fn editor_like(x: i32, y: i32) -> i32 {
        if x % 3 == 0 || y % 3 == 0 {
            0
        } else if x / 10 > y / 10 {
            -1
        } else {
            1
        }
    }

    fn descending_never_equal(x: i32, y: i32) -> i32 {
        if x > y { -1 } else { 1 }
    }

    // Expected orders and outcomes printed by `Arrays.sort(Integer[], c)`
    // on Corretto 8u502.

    #[test]
    fn a_consistent_comparator_sorts_like_java() {
        let mut a = parse(
            "860,218,243,37,769,17,789,576,620,213,465,527,519,359,368,848,645,438,702,176,620,472,180,452,773,132,900,745,576,674,583,125,269,853",
        );
        let mut want = a.clone();
        want.sort();
        assert_eq!(sort(&mut a, |x, y| x.cmp(y) as i32), Ok(()));
        assert_eq!(a, want);
    }

    #[test]
    fn short_lists_use_the_binary_insertion_sort() {
        let mut a = parse("4,3,1,0,1,2,0");
        assert_eq!(sort(&mut a, |x, y| descending_never_equal(*x, *y)), Ok(()));
        assert_eq!(a, parse("4,3,2,1,1,0,0"));
        let mut a = parse("662,449,133,155,471,363,537,684");
        assert_eq!(sort(&mut a, |x, y| editor_like(*x, *y)), Ok(()));
        assert_eq!(a, parse("662,449,155,133,471,363,537,684"));
    }

    #[test]
    fn an_inconsistent_comparator_can_get_through_the_merges() {
        let mut a = parse(
            "887,171,73,664,232,329,631,943,432,80,994,356,846,280,659,806,361,922,0,341,280,554,812,620,413,488,207,404,650,280,345,815,341,751,846,644,26,658",
        );
        assert_eq!(sort(&mut a, |x, y| editor_like(*x, *y)), Ok(()));
        assert_eq!(
            a,
            parse(
                "887,171,994,943,922,806,664,659,631,361,356,329,280,232,80,73,432,846,0,812,815,751,650,658,644,620,554,488,413,404,341,280,207,280,345,341,846,26"
            )
        );
    }

    #[test]
    fn java_gives_up_half_way_and_leaves_a_permutation() {
        let mut a = parse(
            "736,724,660,124,309,661,572,490,408,283,522,245,249,195,954,76,556,620,756,971,612,822,647,205,995,562,153,211,61,771,919,859,673,605",
        );
        assert_eq!(
            sort(&mut a, |x, y| editor_like(*x, *y)),
            Err(SortError::Contract)
        );
        assert_eq!(
            a,
            parse(
                "736,724,660,620,124,309,661,572,490,408,283,522,245,249,195,954,556,76,756,971,612,822,995,919,859,673,647,605,562,211,205,153,61,771"
            )
        );
        let mut a =
            parse("4,0,2,4,1,0,4,2,2,2,0,2,3,4,3,2,2,1,4,0,2,1,1,3,3,1,1,1,2,0,2,0,2,4,0,2,1,3,3");
        assert_eq!(
            sort(&mut a, |x, y| descending_never_equal(*x, *y)),
            Err(SortError::Contract)
        );
        assert_eq!(
            a,
            parse("4,4,4,4,4,4,3,3,3,3,3,3,2,2,2,2,2,2,2,2,2,2,2,2,1,1,1,1,1,1,1,1,0,0,0,0,0,0,0")
        );
    }

    #[test]
    fn min_run_matches_the_jdk() {
        assert_eq!(min_run_length(31), 31);
        assert_eq!(min_run_length(32), 16);
        assert_eq!(min_run_length(33), 17);
        assert_eq!(min_run_length(64), 16);
        assert_eq!(min_run_length(65), 17);
    }

    #[test]
    fn empty_and_single_lists_are_left_alone() {
        let mut a: [i32; 0] = [];
        assert_eq!(sort(&mut a, |_, _| 1), Ok(()));
        let mut a = [5];
        assert_eq!(sort(&mut a, |_, _| 1), Ok(()));
        assert_eq!(a, [5]);
    }
}
