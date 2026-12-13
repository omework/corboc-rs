# Corbo — Règles fondamentales

Ce document constitue le référentiel des règles core validées. Les implications, restrictions temporaires et contrats d’API sont détaillés dans `IMPLICATIONS.md`. Les identifiants CORE sont nouveaux ; les anciens identifiants sont conservés dans le document des implications pour la traçabilité.

## CORE-01 — Propriété exclusive

Toute valeur possède un unique propriétaire actif à un instant donné.

## CORE-02 — Transfert et duplication

Toute transmission de valeur se fait par transfert de propriété par défaut. Toute duplication est explicite et produit une valeur indépendante ; aucune duplication de handles vers une même ressource n’est permise dans le code ordinaire.

## CORE-03 — Contrats de restitution

Les fonctions acquièrent leurs arguments et les blocs acquièrent les valeurs extérieures utilisées ; ils les restituent par défaut. `retain` supprime cette obligation ; `read` interdit la modification. Les valeurs explicitement retournées sont acquises définitivement par l’appelant.

## CORE-04 — Preuve statique

Le compilateur doit prouver la disponibilité, la validité et le respect des contrats sur tous les chemins possibles. À défaut de preuve, il rejette le programme, hors garanties explicitement levées par `unchecked`.

## CORE-05 — Intégrité des transferts partiels

Un transfert partiel impose une restitution obligatoire (`retain` interdit sur un contrat partiel), prouvée avant toute utilisation exigeant la valeur complète et avant sa destruction. La restitution exige une valeur valide du type attendu, non nécessairement la valeur initiale.

## CORE-06 — Initialisation et affectation

Toute déclaration exige une initialisation. Une affectation remplace la valeur précédemment possédée en la détruisant si nécessaire. L’auto-affectation est interdite.

## CORE-07 — Destruction

Les valeurs encore possédées sont détruites automatiquement à la sortie de leur bloc, dans l’ordre inverse des déclarations. Avant toute destruction, le compilateur appelle `clean()`, qui doit restituer la valeur complète, puis détruit ses champs et libère sa mémoire si nécessaire.

## CORE-08 — Concurrence et accès dynamique

Les contrats de propriété restent applicables aux branches concurrentes et aux acquisitions dynamiques. Une valeur transférée ne redevient disponible qu’après restitution. `unchecked` permet de lever explicitement des garanties statiques, dont l’implémentation assume alors la responsabilité.

## CORE-09 — Déballage conditionnel

`?` s’applique aux enums à deux variants dont exactement un porte `#(?)`. Le variant annoté déclenche la propagation ou le contrôle de flux spécifié ; l’autre fournit la valeur à extraire.

## CORE-10 — Erreurs cumulatives et causales

`Error` est le seul type cumulatif du langage. Le compilateur détermine sa composition à partir des erreurs susceptibles de sortir de la fonction et de leurs causes conservées. Chaque erreur porte une valeur typée et éventuellement une cause `from`.
