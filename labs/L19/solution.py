"""Reference for the ownership relation, not a full disk parser or repair tool."""
from collections import Counter


def check_ownership(start, count, allocated, claims):
    outside = {block for block in claims if not start <= block < start + count}
    owners = Counter(block for block in claims if start <= block < start + count)
    return {
        "range": sorted(outside),
        "free_reference": sorted(set(owners) - allocated),
        "duplicate": sorted(block for block, references in owners.items() if references > 1),
        "unowned": sorted(allocated - set(owners)),
    }
