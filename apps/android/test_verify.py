import unittest
from verify import permissions


class Permissions(unittest.TestCase):
    def test_forbidden(self):
        for name in ('INTERNET', 'ACCESS_NETWORK_STATE'):
            with self.subTest(name=name), self.assertRaises(SystemExit):
                permissions("package: org.veildraft.android\nuses-permission: name='android.permission." + name + "'")

    def test_malformed_output(self):
        with self.assertRaises(SystemExit):
            permissions('')

    def test_own_permission(self):
        permissions("package: org.veildraft.android\nuses-permission: name='org.veildraft.android.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION'")
