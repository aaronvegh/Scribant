---
title: People and devices
lead: Invite people, give them roles, groups and mail addresses, make shared mailboxes, and control the devices that connect to your server.
---

## Invite a person

1. Open **Admin**, then **People**.
2. Click **Invite…**.
3. Type the person's name.
4. If you are an Owner, choose their **Role**.
5. Under **Groups**, add the groups that they belong to.
6. Click **Invite**.

Admin shows their invitation: a QR code and a link. Click **Copy Link** or **Share…** to send it.

> [!WARNING]
> **Send the invitation by a way that you trust.** Anyone who has the link can join as that person. The invitation is shown one time.

The invitation works for one device, for 72 hours. The person follows [Getting the apps](/docs/getting-started/getting-the-apps/#joining-with-an-invitation).

The list has four parts: **People**, **Invited** (no device joined yet), **Left** (disabled) and **Mailboxes** (the shared mailboxes).

![People, in Admin on the iPad. The list shows each person with their role. One person is open, with their role, their groups, their device and the buttons for their account.](ipad-admin-people.png "People, in Admin on the iPad")

## If an invitation runs out, or a person loses their devices

1. Open the person in **People**.
2. Click **Invite Again…** for a person who did not join yet. Click **Help Them Recover…** for a person who joined before.

Admin shows a new code. Each earlier code that was not used stops.

To stop a code that you sent to the wrong person, click **Withdraw** on the person's page.

## Roles

A person is an **Owner**, an **Admin**, an **Auditor** or a **Member**. See [who sees Admin](/docs/administering/console/#who-sees-admin).

Only an Owner changes a role: open the person, and choose from **Role**.

## Groups

A group is a set of people, such as Engineering. You can share a space, a folder or a mailbox with a group.

1. Open the person in **People**.
2. Beside **Groups**, click **Change…**.
3. Tick the groups. To make a group, click **New Group…**, type its name, and click **Create**.

The group **All Members** holds everyone in the organisation. You cannot change who is in it.

## Give a person a mail address

A person needs an address on one of your mail domains to get mail from outside your team and to send mail outside.

1. Open the person in **People**.
2. Under **Mail Addresses**, click **Add Address…**.
3. Type the part before the @ sign, and choose the domain.
4. Click **Add Address**.

Admin offers only the domains that are verified. See [Mail domains](/docs/administering/mail-domains/).

Mail from outside to the address arrives in the person's own mailbox. A person can have more than one address.

To take an address away, click **Remove…** beside it. On the iPhone and the iPad, swipe the address. The server then refuses mail from outside to that address. The mailbox, and the mail in it, stay.

### Choose the address that mail goes out from

When a person or a shared mailbox has more than one address, their mail goes out from one of them. At first, this is the oldest address on a verified domain.

To choose a different address, open **Send from** under the addresses. New mail and replies then go out from it, also when a customer wrote to a different address. Mail to all the addresses continues to arrive.

## Shared mailboxes

A shared mailbox, such as `support@`, belongs to a group. Everyone in the group reads its mail and answers from it. In Mail, it shows under **Shared**.

![The shared mailboxes, in Admin on the iPad. One mailbox is open, with its name, the group that reads and answers it, its mail addresses and its tickets.](ipad-admin-mailboxes.png "The shared mailboxes, in Admin on the iPad")

### Make a shared mailbox

The group must exist first. To make a group, see [Groups](#groups).

1. In **People**, choose **Mailboxes**.
2. Click **New Mailbox…**.
3. Type a **Name**, such as Support. Admin suggests its name in Mail, such as `support@`.
4. Under **Read and answered by**, choose the group.
5. Under **Mail from Outside**, type an address and choose a domain. If you do not want an address now, choose **None Yet**.
6. If customers write to this mailbox, turn on **Customers' mail becomes tickets**, and type a **Ticket key**.
7. Click **Create Mailbox**.

### Tickets

With tickets on, each conversation with a customer is a ticket. A ticket has a number, a status, a priority and the person who took it.

The numbers come from the ticket key. With the key `SUPPORT`, the tickets are SUPPORT-1, SUPPORT-2, and so on. A key is a capital letter, then capital letters or digits: two to ten characters.

To turn tickets on or off later, open the mailbox, and change **Customers' mail becomes tickets**. With tickets off, the people of the mailbox claim mail and mark it done.

See [Mail and tickets](/docs/using/mail/#tickets).

### Change a shared mailbox

Open the mailbox in **Mailboxes**.

- **Rename…** changes its name. Its name in Mail stays.
- **Change…**, beside **Read and answered by**, gives it to a different group. The members of that group then read all of its mail, and the first group does not.
- Under **Mail Addresses**, add and remove its addresses, as for a person.

## When a person leaves

**Disable** stops a person's access at once. Each of their devices is revoked, and their codes stop. Their work stays where it is. **Enable** lets them back in, and each device then needs a new code.

**Offboard** is for a person who does not come back.

1. Open the person in **People**, and click **Offboard…**.
2. Under **Hand their work to**, choose a person, or **Nobody**.
3. To give that person their mailbox and **My files** too, turn on **Also hand over their own mailbox and My files**.
4. Confirm.

The account is disabled and the devices are revoked at once. Then:

- The person that you chose becomes the owner of what they owned in spaces.
- Their messages and comments stay under their name.
- Mail that they took from a shared mailbox goes to the person that you chose, or back to the mailbox.
- With the hand-over on, the person that you chose can read their mailbox, but cannot send from it.

Only an Owner disables or offboards an Owner.

## Devices

**Admin**, then **Devices**, lists every device, under the person it belongs to. Each line shows the kind of device, the kind of key and when the device last connected.

![Devices, in Admin on the iPad. The devices are listed under each person. One device is open, with its kind, its key, when it joined and the button to revoke it.](ipad-admin-devices.png "Devices, in Admin on the iPad")

| Kind of key | What it means |
| --- | --- |
| Secure Enclave key | The key is in the device's secure chip and cannot leave it |
| Hardware key | The key is in a different kind of security hardware |
| Software key | The key is in a file, as for a device with no secure chip |

## Approve a device that waits

When the policy **Approve new devices** is on, a new device waits.

1. Open **Admin**, then **Devices**. The **Waiting** part lists the devices that wait.
2. Make sure that the device is the person's own. Ask them, if you are not sure.
3. Click **Approve**, or click **Turn Down…**.

A device that you turn down can never be approved. The person starts again with a new code.

A device does not wait in two cases: when no Owner or Admin has a device that can approve it, and when an Owner or an Admin adds their own device from one that they hold.

## Revoke a device

Revoke a device that is lost or stolen, or that a person does not use.

1. Open the device in **Devices**.
2. Click **Revoke…**, then **Revoke**.

The device cannot connect again. When it next reaches the server, it deletes what it holds of the organisation.

> [!NOTE]
> There is no command that deletes a device's data from far away. A device that is revoked deletes its data when it next connects. A device that stays away longer than the policy **Wipe a device not seen for** deletes its data by itself.
