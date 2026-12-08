# Phone numbers (module)

English · [Español](../es/modules/phone-numbers.md)

Check phone, mobile, fax, and WhatsApp numbers against the country each
place is in. Enable the module in **Settings → Modules**. It adds
validator checks only: its issues appear in the **Issues** tab like any
other and under the number's field in the properties panel, and each
fix waits for you to click it.

![A café selected with phone warnings in the Issues tab and directly under the Telephone and Mobile Phone fields with one-click fixes](../images/phone-numbers.jpg)

The checks read `phone`, `contact:phone`, `mobile`, `contact:mobile`,
`phone:mobile`, `fax`, `contact:fax`, and `contact:whatsapp`:

- **Invalid phone number**: a number that can't exist in that country
  (too short, a range not in use).
- **Phone numbers not separated by ;**: numbers joined with `,`, `/`,
  or words such as "or". The fix puts `;` between them.
- **Not a mobile number in a mobile key**: a landline or a toll-free
  number in `mobile`. The fix moves it to `phone`.
- **Same phone number twice**: in `phone` and `contact:phone`, or twice
  in one key. The fix keeps it in the most used key.
- **Phone number in a numbered key**: `phone_2`, `phone:1` and the like.
  The fix moves the number into `phone`.
- **Phone number written an unusual way**: a valid number without its
  country code, with brackets or dots, or with its extension written
  another way. The fix writes it as the OSM wiki and each country's
  mappers recommend (`+34 912 34 56 78`, `+1-202-555-0143`, toll-free
  numbers national where that is the custom). It's off by default, as
  it finds many: turn it on in **Settings → Validation**.

> [!TIP]
> Spacing between digits is never an issue. Extensions are fine written
> `+1-978-750-1900 ext. 4309` or `x4309`, and in Germany and Austria
> `+49 30 1234567-89`.

Without the module, the **Mapache** pack still catches what needs no
country: numbers joined with commas or words such as "or" (its fix
separates them with `;`) and an email or a website in a phone key. With
the module on, its own checks say it instead.

The rules come from [phone-report](https://github.com/confusedbuffalo/phone-report),
the reports of phone numbers to fix in many countries.
