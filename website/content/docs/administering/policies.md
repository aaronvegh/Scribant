---
title: Policies
lead: The policies are the rules of your organisation. Owners and Admins set them in Admin, and each change is recorded in the audit log.
---

## Change a policy

1. Open **Admin**, then **Policies**.
2. Change the policy.

The change applies at once. A policy that was changed shows who changed it, and when.

![Policies, in Admin on the iPad: each policy with what it does, and its switch or its choice.](ipad-admin-policies.png "Policies, in Admin on the iPad")

## The name of your organisation

**Policies** starts with the name of your organisation. Everyone sees this name in every app. Only an Owner can change it:

1. Open **Admin**, then **Policies**.
2. On the Mac, click **Rename…**. On the iPhone or the iPad, tap **Name**.
3. Enter the new name, then choose **Rename**.

Each device shows the new name in moments. The space that has the name of your organisation gets the new name too, unless someone gave that space a different name. The address of the server and the mail addresses do not change.

On the command line, an Owner can use `scribant admin rename "New name"`.

## Devices

| Policy | Choices | At the start | What it does |
| --- | --- | --- | --- |
| **Approve new devices** | On, Off | Off | On: an Owner or an Admin approves each device before it can connect. Off: an invitation is enough |
| **Allow software keys** | On, Off | On | Lets devices without a Secure Enclave join. They keep their key in a file, and Admin labels them |
| **Wipe a device not seen for** | 30, 60 or 90 days, Never | 30 days | A device that does not connect for this long deletes what it holds of the organisation |
| **Devices per person** | No limit, 2, 3, 5, 10 | No limit | The most devices that one person can have |

These policies apply to devices that join after the change. No device that already joined is revoked.

Admin marks **Never**, for **Wipe a device not seen for**, as less safe than the value at the start.

## Sharing and mail

| Policy | Choices | At the start | What it does |
| --- | --- | --- | --- |
| **Who can create spaces** | All members; Owners and Admins | All members | The person who makes a space manages it |
| **Who can send mail outside the org** | Each mailbox's people; Owners and Admins; Nobody | Each mailbox's people | Who can send from a mailbox that has an address on a verified domain |
| **Link previews** | On, Off | On | The server gets a preview of each link to a site outside. Off deletes the previews that are kept |
| **Read receipts on mail inside the org** | On, Off | On | The sender sees when their mail was read |

## Keeping and access

| Policy | Choices | At the start | What it does |
| --- | --- | --- | --- |
| **Keep what is in the Trash for** | 7, 30 or 90 days | 30 days | After this time, the server deletes what was in the trash, and it cannot come back |
| **Emergency access needs a second approver** | On, Off | Off | On: a different Owner or Admin approves each request. See [Emergency access](/docs/administering/emergency-access/) |
| **Push through the relay** | On, Off | On | Notifications reach iPhones and iPads through our relay, which sees no content. See [Notifications on phones](/docs/running/notifications/) |

## Policies for a new organisation

For a team of a few people who know each other, the values at the start are sensible.

For a larger team, think about these two:

- Turn **Approve new devices** on. An invitation that reaches the wrong person is then not enough to join.
- Turn **Emergency access needs a second approver** on. No one person can then read a space that is not theirs.
