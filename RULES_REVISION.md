# Corbo — Zero Ref : règles fondamentales

Révision du 14 décembre 2026. Ce document remplace le précédent référentiel de propriété. Les exemples et mécanismes d'application sont séparés dans [les implications](RULES_REVISION_IMPLICATIONS.md).

Les effets des opérateurs d’affectation sont amendés par
`ASSIGNMENT_OPERATORS_REVISION.md` : `=` est définitif pour les valeurs non
copiables et copie les scalaires ; `:=` établit une acquisition temporaire
vers une position accessible, non initialisée et éligible.

Les qualificateurs de paramètres se placent après le deux-points :
`value: retain read send T`, dans cet ordre avec chaque qualificateur optionnel.
`send` impose l'éligibilité au transfert entre threads, vérifiée sur les valeurs
stockées et captures. Les types sont send par défaut ; `struct Local: !send {}`
ou `enum Local: !send { Value }` retire cette propriété au type déclaré.
Cette syntaxe remplace `#(thread:transfer=false)`, désormais rejetée par le
compilateur. La restriction se propage automatiquement et
transitivement aux types englobants : un type contenant une valeur non-send
est lui-même non-send, même sans qualificateur explicite sur sa déclaration.
Le marqueur ne constitue pas un
trait et ne modifie pas les effets de read/retain. Voir
`docs/stages/38-parameter-qualifiers-send.md`.

Un type peut également être déclaré `struct Config: read { ... }` ou
`enum Choice: read { ... }`. La restriction s'applique aux valeurs construites et
se propage vers leurs composants et les appels imbriqués. Le constructeur peut
initialiser son propre stockage jusqu'à la complétion, sans contourner les
contrats read extérieurs ni ceux des valeurs déjà construites. `clean` ne reçoit
aucun privilège de mutation supplémentaire. La combinaison avec le marqueur
non-send s'écrit `: read !send`. Les copies scalaires indépendantes, les transferts,
les restitutions et la destruction conservent leurs règles ordinaires. Voir
`docs/stages/41-type-read.md`.

## CORE-01 — Propriété exclusive

Toute valeur vivante possède un unique propriétaire actif. Seul le label actif peut accéder à la valeur. Un label masqué ne peut pas être utilisé.

## CORE-02 — Transfert

Un transfert est temporaire par défaut : il masque exclusivement le label source au profit du label receveur. Il ne nécessite pas de déplacement physique de la valeur. Les transferts successifs forment conceptuellement une pile de labels.

## CORE-03 — Restitution

Toute acquisition temporaire impose une restitution à la fin de vie du receveur, avec une valeur valide du type attendu. La restitution réactive le propriétaire précédent. Aucune obligation de restitution ne peut survivre à sa destination.

## CORE-04 — Retain

`retain` est un contrat de non-restitution : le receveur ne restitue pas la valeur et assume la responsabilité de sa destruction ou de son transfert définitif ultérieur. Il ne peut pas annuler une obligation de restitution préexistante.

## CORE-05 — Intégrité

Une valeur doit être complète et valide avant toute utilisation exigeant son intégralité et avant sa destruction. Toute acquisition partielle impose le rétablissement de son intégrité. Cette exigence s'applique récursivement aux propriétaires englobants.

## CORE-06 — Destruction

La fin de vie d'un propriétaire définitif entraîne la destruction de la valeur, sauf transfert de cette responsabilité. La fin de vie d'un propriétaire temporaire entraîne une restitution, non une destruction de la valeur restituée.

## CORE-07 — Propriété définitive des champs de structure

Une structure doit posséder définitivement chacun de ses champs. Aucun champ
ne peut porter une obligation de restitution envers un propriétaire extérieur
à la structure.

Cette règle s’applique dès l’initialisation du champ et à chaque remplacement.
Lorsqu’un autre label acquiert temporairement un champ, c’est ce label qui
doit restituer la valeur à la structure (CORE-03 et CORE-05).

## Sémantique générale du retour

Lors d'un `return`, toutes les valeurs locales définitivement possédées, directement ou indirectement, par la valeur retournée sont automatiquement `retain`. Les obligations de restitution envers des propriétaires extérieurs à la fonction sont conservées. Les labels intermédiaires qui disparaissent ne constituent pas des destinations de restitution.

Le retour ne permet pas de déroger à CORE-07.

## Politique de vérification

Refuser les violations démontrables statiquement. Lorsque la validité ne peut pas être établie statiquement mais peut être garantie dynamiquement, effectuer la vérification à l'exécution ; une violation déclenche un `failure` fatal. Une opération dont la sûreté ne peut être garantie par aucun de ces moyens est interdite dans le code vérifié. `unchecked` constitue une frontière explicite de responsabilité.

La stratégie d'analyse (locale ou plus large) n'est pas une règle fondamentale.
