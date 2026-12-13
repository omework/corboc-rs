# Corbo — Implications des règles fondamentales

Ce document détaille les conséquences, restrictions et contrats spécifiques associés aux règles de `RULES.md`. Les anciens identifiants servent de références de traçabilité et de cas de test, non de nouvelles règles fondamentales. Les restrictions temporaires et décisions ouvertes ne sont pas des principes permanents.

## CORE-01 — Propriété exclusive

- **OWN-001** — Toute valeur possède un unique propriétaire actif à un instant donné.

- **OWN-004** — Un transfert est logique et n'impose pas de déplacement physique en mémoire.

- **MEM-002** — Les abstractions de ressources partagées doivent préserver l'exclusivité de l'accès à la valeur sous-jacente.

- **MEM-003** — `A<T>` représente une allocation dans un pool à propriétaire unique.

- **MEM-004** — `Mow` (Multi Own) permet plusieurs handles monothread, mais un seul propriétaire actif de la valeur ; l'acquisition exclusive impose la restitution.

- **MEM-005** — Le mutex assure l'acquisition exclusive en contexte multithread ; la valeur doit être restituée avant la libération du verrou.

## CORE-02 — Transfert et duplication

- **OWN-002** — Le transfert de propriété est le comportement par défaut.

- **OWN-003** — Toute duplication implicite est interdite, y compris pour les types primitifs.

- **ASN-002** — Une affectation transfère la propriété de la valeur source ; son ancien emplacement devient indisponible.

- **DUP-001** — La duplication est explicite et repose sur une seule opération, actuellement nommée `clone()` ; il n'existe pas de mécanisme `Copy` distinct.

- **DUP-002** — Le clonage produit une valeur indépendante et ne crée aucun nouveau droit d'accès à une ressource possédée par l'original.

- **DUP-003** — Le clonage respecte les règles ordinaires de disponibilité : une structure incomplète ne peut être clonée intégralement, mais ses champs disponibles peuvent l'être.

- **DUP-004** — La duplication de handles vers une même ressource est interdite dans le code soumis aux garanties ordinaires de propriété.

## CORE-03 — Contrats de restitution

- **FUN-001** — Les arguments sont implicitement transférés à la fonction appelée.

- **FUN-002** — Par défaut, la modification des arguments est autorisée et leur restitution est obligatoire au retour.

- **FUN-003** — `retain` supprime l'obligation de restitution ; l'appelant perd définitivement la propriété transférée.

- **FUN-004** — `read` interdit la modification sans supprimer l'exclusivité de la propriété. Cette interdiction s'applique également aux appels imbriqués.

- **FUN-005** — `read` et `retain` sont combinables ; leurs contraintes respectives s'appliquent simultanément.

- **FUN-006** — La restitution exige une valeur valide du type attendu, sans imposer l'identité de la valeur initiale, sous réserve des autres contraintes du contrat, notamment `read`.

- **FUN-007** — Une valeur explicitement retournée est acquise définitivement par le bloc appelant.

- **FUN-008** — Un constructeur suit les règles ordinaires des fonctions et retourne une valeur possédée.

- **BLK-001** — Les blocs suivent les mêmes principes de transfert et de restitution que les fonctions.

- **BLK-002** — Seules les variables extérieures effectivement utilisées sont implicitement transférées au bloc.

- **BLK-003** — Les variables extérieures transférées sont restituées par défaut ; `read` et `retain` précisent leur contrat.

- **CON-001** — La création d'une branche concurrente respecte les mêmes contrats de propriété qu'un appel synchrone.

- **CON-002** — Sans `retain`, la restitution est obligatoire ; avec `retain`, le transfert est définitif.

## CORE-04 — Preuve statique

- **OWN-005** — Toute utilisation exige une preuve statique de disponibilité et de validité sur tous les chemins possibles ; si la preuve échoue, la compilation échoue, hors mécanismes explicitement `unchecked`.

- **BLK-005** — Les conditions, boucles et sorties anticipées doivent respecter les règles générales de disponibilité, de restitution et de destruction sur tous les chemins possibles.

- **CMP-001** — L'analyse de propriété repose sur les contrats des fonctions et l'analyse locale des chemins d'exécution ; l'appelant n'a pas à analyser récursivement les corps des fonctions appelées pour déterminer la disponibilité de ses variables.

- **CMP-002** — Le compilateur doit vérifier que chaque fonction respecte son contrat et que chaque utilisation satisfait les exigences de disponibilité et de validité.

## CORE-05 — Intégrité des transferts partiels

- **PRT-001** — Un champ peut être transféré indépendamment du reste de sa structure, par affectation directe ou par contrat de fonction.

- **PRT-002** — La partie transférée devient indisponible ; les autres parties disponibles restent utilisables.

- **PRT-003** — Une structure incomplète ne peut être utilisée comme une valeur complète.

- **PRT-004** — Le compilateur doit prouver la restitution de chaque partie transférée avant toute utilisation exigeant une structure complète et avant sa destruction.

- **PRT-005** — La restitution d'une partie peut être réalisée avec une autre valeur valide du même type.

- **PRT-006** — Les transferts partiels imbriqués ne sont pas limités en profondeur ; les contrats déterminent les parties nécessaires à chaque opération.

- **PRT-007** — `retain` est interdit dans un contrat portant sur un type partiel.

- **PRT-008** — Le transfert partiel par indice statiquement déterminable est autorisé sous réserve de preuve de validité, de disponibilité et de restitution.

- **PRT-009** — Le transfert partiel par indice dynamique est interdit dans le code ordinaire **pour l'instant**.

## CORE-06 — Initialisation et affectation

- **ASN-001** — Toute déclaration de variable exige une initialisation.

- **ASN-003** — Une nouvelle affectation peut rétablir la disponibilité d'une variable déplacée.

- **ASN-004** — Une affectation remplaçant une valeur encore possédée entraîne la destruction de cette dernière avant l'installation de la nouvelle valeur.

- **ASN-005** — L'auto-affectation `a = a` est interdite.

## CORE-07 — Destruction

- **BLK-004** — Les valeurs créées localement appartiennent au bloc ; celles encore possédées sont détruites à sa sortie.

- **DST-001** — Les valeurs encore possédées par un bloc sont automatiquement détruites à sa sortie, dans l'ordre inverse des déclarations.

- **DST-002** — Chaque type dispose d'une méthode `clean()` générée par défaut, dont le corps est vide et que le développeur peut redéfinir.

- **DST-003** — `clean()` reçoit une valeur valide et complète et doit toujours restituer `self` ; `retain` y est interdit.

- **DST-004** — Le compilateur appelle `clean()`, récupère la valeur, détruit récursivement les champs encore possédés puis libère la mémoire si nécessaire.

## CORE-08 — Concurrence et accès dynamique

- **CON-003** — Les valeurs transférées restent indisponibles pour la branche appelante jusqu'à leur restitution effective.

- **CON-004** — Une annotation déclarative indique au compilateur le point de synchronisation permettant de rétablir la disponibilité des valeurs restituées.

- **CON-005** — Cette annotation ne déclenche pas la synchronisation et ne modifie pas le comportement à l'exécution.

- **MEM-001** — `unchecked` permet de sortir explicitement du cadre des garanties statiques ordinaires. L'implémentation assume la responsabilité des garanties non vérifiées.

- **MEM-006** — L'API de consultation de `Mow` encapsule l'acquisition et la restitution via une closure, sans clonage ; la valeur reçue ne peut être retenue.

- **MEM-007** — L'API de récupération de `Mow` produit une valeur indépendante par clonage, acquise définitivement par l'appelant.

- **ERR-010** — L'accès dynamique aux maillons réutilise le mécanisme d'acquisition exclusive et de restitution de `Mow`, sans exception au modèle de propriété.

## CORE-09 — Déballage conditionnel

- **QST-001** — L'opérateur `?` est générique et piloté par l'annotation `#(?)`, sans traitement privilégié de `Option` ou `Result`.

- **QST-002** — `#(?)` est réservée aux enums à exactement deux variants ; un seul variant porte l'annotation.

- **QST-003** — Le variant annoté déclenche la bifurcation ; le variant non annoté fournit la valeur à extraire et l'exécution se poursuit.

- **QST-004** — `?` sans suffixe propage automatiquement le cas annoté vers l'appelant ; le type de retour doit être compatible.

- **QST-005** — `?.continue` passe à l'itération suivante lorsque le variant annoté est rencontré.

- **QST-006** — `?.break` quitte la boucle lorsque le variant annoté est rencontré.

- **QST-007** — `?.return` quitte la fonction sans valeur lorsque le variant annoté est rencontré.

- **QST-008** — `?.return(value)` retourne la valeur spécifiée lorsque le variant annoté est rencontré ; cette valeur n'est évaluée que dans ce cas.

- **QST-009** — Le compilateur vérifie la validité des branchements, la compatibilité des retours et le respect des contrats de propriété sur chaque chemin.

- **QST-010** — L'utilisation de `?` est facultative ; le développeur peut traiter les variants explicitement avec `match`.

## CORE-10 — Erreurs cumulatives et causales

- **ERR-001** — `Error` est le seul type cumulatif du langage ; sa composition est déterminée par le compilateur.

- **ERR-002** — Les unions d'erreurs propagées sont composées et normalisées sans doublons, sans déclaration manuelle d'enum intermédiaire ni conversion artificielle.

- **ERR-003** — L'accumulation décrit statiquement les types possibles, et non une collection d'erreurs simultanément produites à l'exécution.

- **ERR-004** — Une erreur contient une valeur typée (`type`) et éventuellement une erreur à son origine (`from`).

- **ERR-005** — `from` représente le maillon suivant d'une liste chaînée causale ; le compilateur gère également les types possibles des causes. La normalisation ne doit pas perdre les informations causales.

- **ERR-006** — La chaîne causale n'est pas une pile d'appels ; la propagation par `?` n'impose pas l'ajout d'un maillon.

- **ERR-007** — Le développeur peut construire et retourner explicitement une nouvelle erreur en renseignant sa cause, sans utiliser `?`.

- **ERR-008** — `with<T>(callback)` recherche le type dans l'erreur principale puis récursivement dans ses causes. Si le type est présent, la closure reçoit temporairement la valeur originale sans clonage et doit la restituer ; sinon elle n'est pas appelée.

- **ERR-009** — `of<T>()` effectue une recherche récursive et retourne une `Option<T>` : `Some` contient une valeur indépendante clonée, définitivement acquise par l'appelant ; `None` indique l'absence du type.

- **ERR-011** — Le compilateur accumule uniquement les types des erreurs susceptibles de sortir de la fonction, explicitement retournées ou propagées, ainsi que les causes conservées dans ces erreurs.

- **ERR-012** — Une erreur entièrement traitée localement, ni retournée ni conservée comme cause, ne contribue pas au type cumulatif de sortie.

- **ERR-013** — Les boucles et la récursion ne changent pas la règle d'accumulation des sorties possibles ; une itération ou un appel récursif ne crée pas à lui seul une nouvelle alternative de type.

## Décisions ouvertes (non normatives)

- Validation de la véracité des annotations de synchronisation.
- Nom définitif de l'opération de duplication (`clone` actuellement).
- Éventuelle annotation distincte `#(error)`.
- Représentation mémoire des unions cumulatives et des maillons de la chaîne causale.
- Signatures exactes des API, contraintes de clonabilité et comportement si plusieurs maillons portent le même type (première occurrence proposée).
- Algorithme d'inférence des erreurs, notamment pour les dépendances circulaires et les instanciations génériques récursives. La résolution par point fixe est une stratégie d'implémentation, pas une règle supplémentaire du langage.

## Références

- `RULES.md` — règles fondamentales.
- `OWNERSHIP.md` — spécification de propriété.
- `ERROR_HANDLING.md` — spécification des erreurs.
