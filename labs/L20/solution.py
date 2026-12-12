"""L20 reference. The decoder has already checked the marker itself."""


def plan(count, targets, checksum_ok, read_only):
    if count is None:
        return []  # A cleared marker makes even intact old payload irrelevant.
    if not 1 <= count <= 2304:
        return -5
    if read_only:
        return -30
    if not checksum_ok or len(targets) != count or len(set(targets)) != count:
        return -5
    if any(t != 0 and not 4097 <= t <= 69631 for t in targets):
        return -5
    # The record at slot i contains the final contents of targets[i].
    # Flush the installed data before making the log reusable.
    return list(targets) + ['flush', 'clear', 'flush']
