from importlib.metadata import version

import glide_range_map


def test_package_is_installed() -> None:
    assert version("glide-range-map")
    assert glide_range_map.__doc__
