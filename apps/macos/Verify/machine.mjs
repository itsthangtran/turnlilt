// Whether this is a Mac or a macOS guest, and which signature the two apps must have there. The
// owner's certificate never goes into a guest, so a guest signs with one made there. Only its name is checked.
import { execFileSync } from 'node:child_process';

/** What macOS itself answers. No option or variable of the runner can change it. */
export function machineFrom(answer) {
  const machine = { 0: 'mac', 1: 'guest' }[answer.trim()];
  if (!machine) throw new Error('macOS does not say whether this is a guest');
  return machine;
}

export const MACHINE = machineFrom(execFileSync('/usr/sbin/sysctl', ['-n', 'kern.hv_vmm_present'], { encoding: 'utf8' }));

/**
 * `name` finds the certificate in the output of `security find-identity`, and `rule` is the part of a
 * codesign requirement that only an app signed with it meets. Neither machine accepts the other's.
 */
export const SIGNERS = {
  mac: { title: 'Apple Development', name: '"Apple Development:', rule: 'anchor apple generic' },
  guest: { title: 'Turnlilt Verify Guest', name: '"Turnlilt Verify Guest"', rule: 'certificate leaf[subject.CN] = "Turnlilt Verify Guest"' },
};
export const SIGNER = SIGNERS[MACHINE];
